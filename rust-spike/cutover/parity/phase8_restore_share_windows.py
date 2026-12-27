#!/usr/bin/env python3
"""phase8_restore_share_windows (F11): restore-second-vm and phone-sharing on two fresh Windows 11 machines.

Machine A gets the package, an instance with a LAN address, an owner and a backup. Machine B gets the
package with no instance, a browser and the restore screen. The two rows pass or fail on their own,
judged by the same functions the Linux run uses.

Both machines are reached through `--exec`-style programs (one PowerShell command in, output out).
They talk to each other over a private link between the VMs. The backup archive passes through this
host's served folder for one step and is deleted afterwards. The recovery words and the account are
throwaway test values for one disposable instance. They are never written to the output folder or
printed, but they do travel as a command argument through the local exec program to machine B.

The system permission prompt for sharing cannot be seen by the guest agent. `--uac-command` is run on
this host once per sharing change, with UAC_ACTION set to `on` or `off`, and answers the prompt.

  phase8_restore_share_windows.py --exec-a PROG --exec-b PROG --serve-a URL --serve-b URL \\
      --serve-dir DIR --uac-command CMD --out DIR [--negative wrong-words|sharing-off]

--negative wrong-words  the final restore uses recovery words with two swapped; restore-second-vm must fail
                        because the screen shows the wrong-key refusal (the damaged-archive step runs too).
--negative sharing-off  leave sharing off for the access probe, then enable it to verify the same sign-in succeeds.
Exit 0 both pass, 1 any fail, 3 otherwise incomplete.
"""
import argparse
import base64
import json
import os
import secrets
import shlex
import subprocess
import traceback
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402
import phase8_parity_windows as pw  # noqa: E402

PORT = 5199
DRIVER = 'guest_windows_restore.py'
CHUNK = 700_000
GUEST_FOLDER = r'$env:LOCALAPPDATA\Moss\servers\default'


class Guest:
    """One machine, reached through its exec program. Failures never carry the command text,
    because a command can hold the recovery words."""

    def __init__(self, exec_path, serve, timeout=1800):
        self.exec_path, self.serve, self.timeout = exec_path, serve, timeout

    def ps(self, command, timeout=None):
        try:
            return pw.guest(self.exec_path, command, timeout or self.timeout)
        except subprocess.CalledProcessError as e:
            raise RuntimeError(f'guest command failed (exit {e.returncode})') from None
        except subprocess.TimeoutExpired:
            raise RuntimeError('guest command timed out') from None

    def run(self, script, args='', timeout=None, tail=40):
        """A driver script in the guest's tree. `tail` limits the lines read back; 0 reads all."""
        cmd = f'cd {pw.GUEST_DIR}; & {pw.PY} {script} {args} 2>&1'
        out = self.ps(cmd + (f' | select -Last {tail}' if tail else '') + '; "::exit=$LASTEXITCODE"', timeout)
        lines = out.rstrip().splitlines()
        if not lines or not lines[-1].startswith('::exit='):
            raise RuntimeError(f'{script} gave no exit status')
        if lines[-1] != '::exit=0':
            # driver output can carry secrets only on success paths; a failure shows its own tail
            raise RuntimeError(f'{script} failed ({lines[-1][2:]}): ' + ' | '.join(l.strip() for l in lines[-6:-1])[:600])
        return '\n'.join(lines[:-1])


def last_line(text):
    lines = [l for l in text.strip().splitlines() if l.strip()]
    return lines[-1].strip() if lines else ''


def stage(guest, installer, fixture, python, node, node_modules, restore_dev):
    """Clean run folder with Python, installer, fixture, node and the driver tree. Machine B also needs
    the restore helper."""
    s = guest.serve
    guest.ps(pw.prepare(s, python, installer, fixture, None, node, node_modules))
    guest.ps(f"$ProgressPreference='SilentlyContinue'; cd {pw.GUEST_RUN}; "
             f"iwr -UseBasicParsing {s}/parity.zip -OutFile parity.zip; Expand-Archive parity.zip tree -Force; "
             f"New-Item -ItemType Directory -Force $env:USERPROFILE\\p | Out-Null; "
             f"iwr -UseBasicParsing {s}/{restore_dev} -OutFile $env:USERPROFILE\\p\\restore-dev.exe; 'sent'")


def wait_address(guest, timeout=240, sleep=5):
    """The machine's link-local address on the private link, once Windows has assigned it."""
    end = time.monotonic() + timeout
    while True:
        got = last_line(guest.run(DRIVER, 'address'))
        if got and got != 'none' and got.startswith('169.254.'):
            return got
        if time.monotonic() > end:
            raise RuntimeError('no private-link address appeared')
        time.sleep(sleep)


def pull_archive(a, dest_dir, chunk=CHUNK):
    """Machine A's newest backup, in pieces through the exec program. Returns (name, path)."""
    info = json.loads(last_line(a.run(DRIVER, 'a-archive', tail=0)))
    name = f'f11-{secrets.token_hex(4)}.mossbak'
    path = Path(dest_dir) / name
    done = 0
    with path.open('wb') as f:
        while done < info['size']:
            part = base64.b64decode(last_line(a.run(DRIVER, f'a-archive --offset {done} --length {chunk}', tail=0)))
            if not part:
                raise RuntimeError('archive transfer returned no data')
            f.write(part)
            done += len(part)
    return info['name'], path


def relay_secrets(a, b):
    """Words and account from A to B, in memory only."""
    blob = base64.b64encode(last_line(a.run(DRIVER, 'a-secrets', tail=0)).encode()).decode()
    assert json.loads(base64.b64decode(blob)).get('words'), 'machine A returned no recovery words'
    b.run(DRIVER, f'b-store {blob}')


def change_sharing(a, state, uac, delay, wait=180, sleep=3):
    """Starts the change on A, lets the host answer the permission prompt, waits for the result.
    Returns (ok, detail)."""
    a.run(DRIVER, f'a-sharing {state}')
    answered = None
    if uac:
        time.sleep(delay)
        answered = uac(state)
    end = time.monotonic() + wait
    while True:
        out = last_line(a.run(DRIVER, f'a-sharing-result {state}', tail=0))
        if out != 'pending':
            try:
                result = json.loads(out)
            except ValueError:
                return False, 'unreadable sharing result'
            return bool(result.get('ok')), f'prompt answer exit {answered}, HTTP {result.get("http")}'
        if time.monotonic() > end:
            return False, f'no answer to the sharing change in time (prompt answer exit {answered})'
        time.sleep(sleep)


def host_uac(command):
    """The answer step: a host command, run with UAC_ACTION. Returns its exit code."""
    argv = shlex.split(command)

    def answer(state):
        env = dict(os.environ, UAC_ACTION=state)
        return subprocess.run(argv, env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=300).returncode
    return answer


def link_state(a, b, ip_a):
    """(alive, detail): whether machine B sees machine A on the private link at the link layer."""
    mac = last_line(a.run(DRIVER, 'a-mac'))
    if mac == 'none':
        return False, 'machine A has no hardware address on the link'
    got = json.loads(last_line(b.run(DRIVER, f'b-link --ip {ip_a} --mac {mac}')))
    return bool(got['alive']), 'neighbour entry ' + ('matches machine A' if got['alive'] else f'is {got["mac"]}')


def run_rows(a, b, ip_a, out, serve_dir, negative=None, rows_wanted=('sharing', 'restore'), uac=None,
             uac_delay=6, source_name='machine'):
    rows = {r: core.Row(r, 'backup' if r.startswith('restore') else 'access', r)
            for r in ('restore-second-vm', 'phone-sharing')}
    origin = f'https://{ip_a}:{PORT}'

    def probe():
        got = json.loads(last_line(b.run(DRIVER, f'b-probe --origin {origin} --cert $env:USERPROFILE\\a-cert.pem')))
        print('probe', got['state'], got['detail'])
        return got['state'], got['detail']

    if 'sharing' in rows_wanted:
        before = probe()
        turned_on = 'skipped'
        if negative != 'sharing-off':
            turned_on, detail = change_sharing(a, 'on', uac, uac_delay)
            print('sharing on', turned_on, detail)
        on = probe()
        link = link_state(a, b, ip_a)
        print('link', *link)
        # After recording the off control, prove the same client, credentials and
        # server work by enabling sharing and repeating the signed-in probe.
        recovered = None
        if negative == 'sharing-off' and link[0]:
            enabled, detail = change_sharing(a, 'on', uac, uac_delay)
            recovered = enabled and probe()[0] == core.ANSWERED
        off_ok, detail = change_sharing(a, 'off', uac, uac_delay)
        print('sharing off', off_ok, detail)
        after = probe()
        core.judge_sharing_linked(rows['phone-sharing'], before, on, after, *link)
        if negative == 'sharing-off' and link[0]:
            row = rows['phone-sharing']
            if not recovered or not off_ok or after[0] != core.REFUSED:
                row.set(core.INCOMPLETE, 'the signed-in sharing check did not recover and close when toggled')
            elif before[0] == on[0] == core.REFUSED:
                row.set(core.FAIL, 'sharing was off on a live link; the same sign-in succeeded when sharing was enabled')
            else:
                row.set(core.INCOMPLETE, 'the off control did not observe both refusals')
        if turned_on not in ('skipped', True):
            rows['phone-sharing'].set(core.FAIL, 'the owner could not turn sharing on')
    if 'restore' in rows_wanted:
        flag = ' --wrong-words' if negative == 'wrong-words' else ''
        rc, detail, have_result, stdout = 1, 'no restore result was written', False, ''
        try:
            b.run(DRIVER, f'b-restore --out $env:USERPROFILE\\restore.json --source-name {source_name}{flag}', tail=5)
        except RuntimeError:
            pass
        try:
            res = json.loads(b.ps(r'[IO.File]::ReadAllText("$env:USERPROFILE\restore.json")'))
            rc = res['returncode']
            have_result = True
            lines = [l.strip() for l in res['stderr'].splitlines() if l.strip() and not l.startswith('Node.js')]
            detail = ' / '.join(lines[-3:])
            stdout = res.get('stdout', '')
        except (ValueError, RuntimeError, KeyError):
            pass
        if have_result:
            core.judge_restore_windows(rows['restore-second-vm'], rc, stdout, detail[:160], control=negative == 'wrong-words')
        else:
            rows['restore-second-vm'].set(core.INCOMPLETE, detail)
    results = {'negative': negative, 'verdict': core.verdict(list(rows.values())),
               'rows': [r.as_json() for r in rows.values()]}
    Path(out).mkdir(parents=True, exist_ok=True)
    (Path(out) / 'results.json').write_text(json.dumps(results, indent=1))
    return results


def main(argv=None):
    ap = argparse.ArgumentParser()
    for n in ('exec-a', 'exec-b', 'serve-a', 'serve-b'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--serve-dir', required=True, type=Path)
    ap.add_argument('--out', required=True, type=Path)
    ap.add_argument('--installer', default='Moss-7.0.0-setup.exe')
    ap.add_argument('--fixture', default='instance-fixture.exe')
    ap.add_argument('--python', default='py.zip')
    ap.add_argument('--node', default='node-win.zip')
    ap.add_argument('--node-modules', default='playwright-nm.zip')
    ap.add_argument('--restore-dev', default='restore-dev.exe')
    ap.add_argument('--uac-command', help='host command that answers the permission prompt (gets UAC_ACTION)')
    ap.add_argument('--negative', choices=['wrong-words', 'sharing-off'])
    ap.add_argument('--lock-probe', action='store_true', help='log which files give lock error 33 after owner setup and who holds them')
    ap.add_argument('--rows-only', action='store_true', help='machines already staged and backed up by an earlier run')
    ap.add_argument('--ip-a', help='with --rows-only, machine A private-link address')
    o = ap.parse_args(argv)
    a, b = Guest(o.exec_a, o.serve_a), Guest(o.exec_b, o.serve_b)
    try:
        if o.rows_only:
            assert o.ip_a, '--rows-only needs --ip-a'
            ip_a = o.ip_a
        else:
            pw.pack(o.serve_dir / 'parity.zip')
            for g in (a, b):
                stage(g, o.installer, o.fixture, o.python, o.node, o.node_modules, o.restore_dev)
            ip_a = wait_address(a)
            wait_address(b)
            inputs = rf'--inputs {pw.GUEST_RUN}\in'
            a.run('guest_windows.py', f'setup {inputs} --share-ip {ip_a}', timeout=3600)
            b.run('guest_windows.py', f'setup {inputs} --no-instance', timeout=3600)
            b.run(DRIVER, 'b-prepare')
            a.run(DRIVER, 'a-prepare' + (' --lock-probe' if o.lock_probe else ''), timeout=1800)
            if o.lock_probe:
                Path(o.out).mkdir(parents=True, exist_ok=True)
                (Path(o.out) / 'lock-probe.json').write_text(last_line(a.run(DRIVER, 'a-lock-log', tail=0)))
            name, path = pull_archive(a, o.serve_dir)
            try:
                b.ps(f"$ProgressPreference='SilentlyContinue'; $d=\"$env:USERPROFILE\\restore-archive\"; "
                     f"Remove-Item $d -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $d | Out-Null; "
                     f"iwr -UseBasicParsing {b.serve}/{path.name} -OutFile \"$d\\{name}\"; 'archive in place'")
            finally:
                path.unlink(missing_ok=True)
            relay_secrets(a, b)
            pem = a.ps(f'[IO.File]::ReadAllText("{GUEST_FOLDER}\\tls\\certificate.pem")')
            b.ps("Set-Content -Path $env:USERPROFILE\\a-cert.pem -Encoding ascii -Value @'\n" + pem.strip() + "\n'@")
        source = last_line(a.ps('$env:COMPUTERNAME'))
        uac = host_uac(o.uac_command) if o.uac_command else None
        results = run_rows(a, b, ip_a, o.out, o.serve_dir, o.negative, uac=uac, source_name=source)
    except Exception as e:  # a broken VM is incomplete, never a verdict on either row
        print(f'incomplete: {type(e).__name__}: {e}')
        traceback.print_exc()
        return core.EXIT[core.INCOMPLETE]
    print(json.dumps(results, indent=1))
    return core.EXIT[results['verdict']]


if __name__ == '__main__':
    sys.exit(main())
