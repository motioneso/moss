"""Targeted checks on an already moved, synthetic rehearsal instance.

Never run on production or a real-data copy. Credentials stay in the guest. Only
statuses leave it. Use the parity runner's real routes and result judges; this
adapter supplies the moved instance's paths rather than a fresh-install path.
"""
import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "parity"))
import parity_core as core  # noqa: E402


class WithheldWrite:
    """Control: omit only the write, then let the real read-back judge run."""

    def __init__(self, client, mid):
        self.client, self.mid = client, mid

    def call(self, method, path, body=None, **kwargs):
        write = core.PROBES[self.mid]['write']
        is_write_tool = self.mid != 'meals' or (body or {}).get('tool') == 'meals.household.save'
        if is_write_tool and method == write[0] and path == f'/api/m/{self.mid}' + write[1]:
            # Use an actual read response, not a fabricated success response.
            read = core.PROBES[self.mid]['back']
            payload = read[2]('') if callable(read[2]) else read[2]
            return self.client.call(read[0], f'/api/m/{self.mid}' + read[1], payload, **kwargs)
        return self.client.call(method, path, body, **kwargs)


class WrongTask:
    """Control: read a different real task after the selected job completes."""

    def __init__(self, client):
        self.client = client

    def call(self, method, path, body=None, **kwargs):
        if method == 'GET' and path.startswith('/api/m/tasks/tasks/'):
            status, made = self.client.call('POST', '/api/m/tasks/tasks', {'title': 'F20 control'})
            if status not in (200, 201):
                raise AssertionError('control task could not be created')
            path = '/api/m/tasks/tasks/' + (made.get('task') or made)['id']
        return self.client.call(method, path, body, **kwargs)


def check(client, name, negative=False):
    if name == 'tasks-deferred-status':
        status, _ = core.job_tasks_deferred_status(WrongTask(client) if negative else client, {})
        return {'check': name, 'status': status, 'control': negative}
    if name not in ('finance', 'meals'):
        raise ValueError('unknown rehearsal check')
    row = core.Row(f'module:{name}:write', 'modules', name)
    core.run_probe(WithheldWrite(client, name) if negative else client, [row], name)
    return {'check': name, 'status': row.status, 'control': negative}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--instance', type=Path, required=True)
    ap.add_argument('--account', type=Path, required=True, help='private generated account JSON')
    ap.add_argument('--check', choices=('tasks-deferred-status', 'finance', 'meals'), required=True)
    ap.add_argument('--negative', action='store_true')
    ap.add_argument('--out', type=Path, required=True)
    args = ap.parse_args()
    origin = json.loads((args.instance / 'running.json').read_text())['origin']
    client = core.Client(origin, args.instance / 'tls/certificate.pem')
    account = json.loads(args.account.read_text())
    status, _ = client.call('POST', '/api/auth/sign-in/email',
                            {'email': account['email'], 'password': account['password']})
    if status != 200:
        raise RuntimeError('generated account sign-in failed')
    client.wait('/api/modules/catalog-view', deadline=300)
    if args.check in ('finance', 'meals'):
        errors = core.install_optional(client, [args.check])
        if errors:
            raise RuntimeError('optional module install failed')
    result = check(client, args.check, args.negative)
    args.out.write_text(json.dumps(result) + '\n')
    print(json.dumps(result), flush=True)
    return core.EXIT[result['status']]


if __name__ == '__main__':
    sys.exit(main())
