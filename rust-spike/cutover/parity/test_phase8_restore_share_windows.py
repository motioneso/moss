"""Tests for the two-machine Windows restore and sharing run. Fake machines, no VM."""
import base64
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402
import phase8_restore_share_windows as run  # noqa: E402

WORDS = ['alpha', 'bravo']
SECRET_PASSWORD = 'hunter2-test'
DAMAGED = 'damaged archive target listing: []\n'
REFUSED_OUT = DAMAGED + core.CONTROL_REFUSED + '\n'


class FakeA:
    """Machine A. Sharing answers only after the host answered the prompt."""

    def __init__(self, archive=b'0123456789' * 5, prompt_answered=lambda: True):
        self.archive, self.calls, self.state, self.answered = archive, [], None, prompt_answered
        self.results = {}

    def run(self, script, args='', timeout=None, tail=40):
        self.calls.append(args)
        if args.startswith('a-archive --offset'):
            parts = dict(zip(args.split()[1::2], args.split()[2::2]))
            o, n = int(parts['--offset']), int(parts['--length'])
            return base64.b64encode(self.archive[o:o + n]).decode()
        if args == 'a-archive':
            return json.dumps({'name': 'x.mossbak', 'size': len(self.archive)})
        if args == 'a-mac':
            return 'aa-bb-cc-dd-ee-ff'
        if args == 'a-secrets':
            return json.dumps({'words': WORDS, 'account': {'email': 'e', 'password': SECRET_PASSWORD}})
        if args.startswith('a-sharing-result'):
            st = args.split()[1]
            if st in self.results and self.answered():
                return json.dumps({'ok': True, 'http': 200})
            return 'pending'
        if args.startswith('a-sharing '):
            self.results[args.split()[1]] = True
            return 'started'
        return ''

    def ps(self, command, timeout=None):
        return ''


class FakeB:
    def __init__(self, probes, restore_rc=0, stdout=None, link=True):
        self.probes, self.restore_rc, self.calls, self.link = list(probes), restore_rc, [], link
        self.stdout = DAMAGED if stdout is None else stdout

    def run(self, script, args='', timeout=None, tail=40):
        self.calls.append(args)
        if args.startswith('b-probe'):
            state, detail = self.probes.pop(0)
            return json.dumps({'state': state, 'detail': detail})
        if args.startswith('b-link'):
            return json.dumps({'alive': self.link, 'mac': 'aa-bb-cc-dd-ee-ff' if self.link else None})
        return ''

    def ps(self, command, timeout=None):
        return json.dumps({'returncode': self.restore_rc, 'stderr': 'boom' if self.restore_rc else '', 'stdout': self.stdout})


def rows(out):
    return {r['id']: r for r in json.loads((Path(out) / 'results.json').read_text())['rows']}


class Rows(unittest.TestCase):
    def go(self, a, b, negative=None, uac=None):
        with tempfile.TemporaryDirectory() as d:
            result = run.run_rows(a, b, '169.254.1.1', d, d, negative, uac=uac, uac_delay=0, source_name='PC')
            return result, rows(d)

    def test_both_pass_when_sharing_answers_only_while_on(self):
        order = []
        a = FakeA()
        b = FakeB([(core.REFUSED, 'x'), (core.ANSWERED, ''), (core.REFUSED, 'x')])
        result, r = self.go(a, b, uac=lambda s: order.append(s) or 0)
        self.assertEqual(result['verdict'], 'pass')
        self.assertEqual(order, ['on', 'off'])  # the prompt is answered once per change

    def test_sharing_off_control_fails_the_sharing_row(self):
        b = FakeB([(core.REFUSED, 'x'), (core.REFUSED, 'x'), (core.ANSWERED, ''), (core.REFUSED, 'x')])
        result, r = self.go(FakeA(), b, 'sharing-off')
        self.assertEqual(r['phone-sharing']['status'], core.FAIL)

    def test_wrong_words_control_fails_because_the_screen_refused(self):
        b = FakeB([(core.REFUSED, ''), (core.ANSWERED, ''), (core.REFUSED, '')], stdout=REFUSED_OUT)
        result, r = self.go(FakeA(), b, 'wrong-words', uac=lambda s: 0)
        self.assertEqual(r['restore-second-vm']['status'], core.FAIL)
        self.assertIn('refused the wrong recovery words', r['restore-second-vm']['reason'])
        self.assertTrue(any('--wrong-words' in c for c in b.calls))

    def test_wrong_words_control_that_times_out_is_incomplete_not_a_refusal(self):
        b = FakeB([(core.REFUSED, ''), (core.ANSWERED, ''), (core.REFUSED, '')], restore_rc=1)
        result, r = self.go(FakeA(), b, 'wrong-words', uac=lambda s: 0)
        self.assertEqual(r['restore-second-vm']['status'], core.INCOMPLETE)

    def test_control_without_the_damaged_step_is_incomplete(self):
        b = FakeB([(core.REFUSED, ''), (core.ANSWERED, ''), (core.REFUSED, '')], stdout=core.CONTROL_REFUSED + '\n')
        result, r = self.go(FakeA(), b, 'wrong-words', uac=lambda s: 0)
        self.assertEqual(r['restore-second-vm']['status'], core.INCOMPLETE)
        self.assertIn('damaged-archive step did not run', r['restore-second-vm']['reason'])

    def test_positive_restore_without_the_damaged_step_fails(self):
        b = FakeB([(core.REFUSED, ''), (core.ANSWERED, ''), (core.REFUSED, '')], stdout='ok\n')
        result, r = self.go(FakeA(), b, uac=lambda s: 0)
        self.assertEqual(r['restore-second-vm']['status'], core.FAIL)

    def test_dead_link_makes_the_sharing_row_incomplete_not_failed(self):
        b = FakeB([(core.REFUSED, 'x'), (core.REFUSED, 'x'), (core.REFUSED, 'x')], link=False)
        result, r = self.go(FakeA(), b, 'sharing-off')
        self.assertEqual(r['phone-sharing']['status'], core.INCOMPLETE)
        self.assertIn('link', r['phone-sharing']['reason'])

    def test_sharing_off_control_fails_only_with_the_link_alive(self):
        b = FakeB([(core.REFUSED, 'x'), (core.REFUSED, 'x'), (core.ANSWERED, ''), (core.REFUSED, 'x')], link=True)
        result, r = self.go(FakeA(), b, 'sharing-off')
        self.assertEqual(r['phone-sharing']['status'], core.FAIL)
        self.assertTrue(any(c.startswith('b-link --ip 169.254.1.1 --mac aa-bb-cc-dd-ee-ff') for c in b.calls))

    def test_sharing_control_requires_the_same_sign_in_to_recover(self):
        b = FakeB([(core.REFUSED, 'error')] * 4)
        _, rows = self.go(FakeA(), b, 'sharing-off')
        self.assertEqual(rows['phone-sharing']['status'], core.INCOMPLETE)

    def test_unanswered_prompt_fails_sharing_not_silently_passes(self):
        a = FakeA(prompt_answered=lambda: False)
        b = FakeB([(core.REFUSED, ''), (core.REFUSED, ''), (core.REFUSED, '')])
        with mock.patch.object(run, 'change_sharing', wraps=lambda *x, **k: (False, 'no answer')):
            result, r = self.go(a, b, uac=lambda s: 1)
        self.assertEqual(r['phone-sharing']['status'], core.FAIL)

    def test_missing_restore_result_is_incomplete_never_a_verdict(self):
        b = FakeB([(core.REFUSED, ''), (core.ANSWERED, ''), (core.REFUSED, '')])
        b.ps = lambda command, timeout=None: (_ for _ in ()).throw(RuntimeError('gone'))
        result, r = self.go(FakeA(), b, uac=lambda s: 0)
        self.assertEqual(r['restore-second-vm']['status'], core.INCOMPLETE)

    def test_output_folder_never_holds_the_words_or_password(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = FakeA(), FakeB([(core.REFUSED, ''), (core.ANSWERED, ''), (core.REFUSED, '')])
            run.relay_secrets(a, b)
            run.run_rows(a, b, '169.254.1.1', d, d, uac=lambda s: 0, uac_delay=0)
            text = ''.join(p.read_text() for p in Path(d).rglob('*') if p.is_file())
            for secret in (*WORDS, SECRET_PASSWORD):
                self.assertNotIn(secret, text)


class Transfer(unittest.TestCase):
    def test_archive_arrives_whole_in_pieces(self):
        with tempfile.TemporaryDirectory() as d:
            a = FakeA(archive=bytes(range(200)) * 3)
            name, path = run.pull_archive(a, d, chunk=64)
            self.assertEqual(name, 'x.mossbak')
            self.assertEqual(path.read_bytes(), a.archive)
            self.assertGreater(sum('--offset' in c for c in a.calls), 3)

    def test_secrets_are_stored_on_b_but_a_guest_failure_hides_the_command(self):
        a, b = FakeA(), FakeB([])
        run.relay_secrets(a, b)
        stored = [c for c in b.calls if c.startswith('b-store ')][0].split()[1]
        self.assertEqual(json.loads(base64.b64decode(stored))['words'], WORDS)
        g = run.Guest('/nonexistent-exec', 'http://x')
        with mock.patch.object(run.pw, 'guest', side_effect=subprocess.CalledProcessError(1, ['exec', SECRET_PASSWORD])):
            with self.assertRaises(RuntimeError) as e:
                g.ps('secret ' + SECRET_PASSWORD)
        self.assertNotIn(SECRET_PASSWORD, str(e.exception))
        self.assertNotIn(SECRET_PASSWORD, repr(e.exception.__cause__))


class Main(unittest.TestCase):
    def test_a_broken_machine_is_incomplete_not_a_verdict(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(run.pw, 'pack', side_effect=OSError('x')):
            code = run.main(['--exec-a', 'a', '--exec-b', 'b', '--serve-a', 'http://a', '--serve-b', 'http://b',
                             '--serve-dir', d, '--out', d])
        self.assertEqual(code, core.EXIT[core.INCOMPLETE])

    def test_prompt_answer_command_gets_the_action(self):
        with mock.patch.object(run.subprocess, 'run', return_value=mock.Mock(returncode=0)) as m:
            self.assertEqual(run.host_uac('answer --flag')('on'), 0)
        self.assertEqual(m.call_args.kwargs['env']['UAC_ACTION'], 'on')
        self.assertEqual(m.call_args.args[0], ['answer', '--flag'])

    def test_pack_carries_the_restore_screen_script(self):
        import zipfile
        with tempfile.TemporaryDirectory() as d:
            names = zipfile.ZipFile(run.pw.pack(Path(d) / 'p.zip')).namelist()
        self.assertIn('rust-spike/backup/tools/restore-browser.mjs', names)
        self.assertIn('rust-spike/cutover/parity/guest_windows_restore.py', names)



class GuestExitStatus(unittest.TestCase):
    def guest(self, output):
        g = run.Guest('x', 'http://s')
        g.ps = lambda command, timeout=None: output
        return g

    def test_zero_exit_returns_the_output(self):
        self.assertEqual(self.guest('hello\n::exit=0\n').run('d.py', tail=0), 'hello')

    def test_driver_failure_is_raised_with_its_tail(self):
        with self.assertRaises(RuntimeError) as ctx:
            self.guest('boom line\n::exit=1\n').run('d.py', tail=0)
        self.assertIn('boom line', str(ctx.exception))

    def test_missing_exit_marker_is_a_failure(self):
        with self.assertRaises(RuntimeError):
            self.guest('hello\n').run('d.py', tail=0)


if __name__ == '__main__':
    unittest.main()
