"""Controls for parity checks on an already moved synthetic instance.

The caller supplies the existing authenticated client and guest SQL adapter.
No instance is created here. Export controls redirect one real download to a
different real export; they never fabricate a response or a worker result.
"""
from unittest.mock import patch
import uuid


class ExportReadControl:
    def __init__(self, client, replacement):
        self.client = client
        self.replacement = replacement
        self.redirects = 0

    def call(self, method, path, body=None, **kwargs):
        if method == 'GET' and path.startswith('/api/me/export/download/'):
            self.redirects += 1
            path = '/api/me/export/download/' + self.replacement
        return self.client.call(method, path, body, **kwargs)


def control_detected(status, redirects, observations):
    """A failed setup or failed worker must never count as a checker control."""
    return (status == 'fail' and redirects == 1 and observations == [
        {'completed': True, 'resultPresent': False}])


def export_check(client, ctx, kind, negative=False):
    import job_rows

    checks = {'host:export.build': job_rows.job_export_build,
              'host:export.cleanup': job_rows.job_export_cleanup}
    if kind not in checks:
        raise ValueError('unsupported export kind')
    replacement = None
    if negative:
        # Build this before the tested build plants its marker. For cleanup,
        # this export stays fresh while the tested export is expired and swept.
        replacement, why = job_rows._start_export(client)
        if replacement is None:
            raise RuntimeError('control export could not be created: ' + why)
        job_rows._wait_export(client, replacement)
    wrong = ExportReadControl(client, replacement)
    observations = []
    real_judge = job_rows.judge_run

    def judge(run, result_ok, why=''):
        observations.append({'completed': run.get('state') == 'completed',
                             'resultPresent': bool(result_ok)})
        return real_judge(run, result_ok, why)

    # Cleanup first downloads the target to establish that its file exists.
    # Redirect only its final read, after the real cleanup has completed.
    class CleanupReadControl(ExportReadControl):
        def __init__(self):
            super().__init__(client, replacement)
            self.downloads = 0

        def call(self, method, path, body=None, **kwargs):
            if method == 'GET' and path.startswith('/api/me/export/download/'):
                self.downloads += 1
                if self.downloads == 1:
                    return client.call(method, path, body, **kwargs)
            return super().call(method, path, body, **kwargs)

    if kind == 'host:export.cleanup':
        wrong = CleanupReadControl()
    with patch.object(job_rows, 'judge_run', judge):
        status, reason = checks[kind](wrong if negative else client, ctx)
    return {'kind': kind, 'status': status, 'control': negative,
            'resultJudges': observations, 'wrongReads': wrong.redirects,
            'controlDetected': negative and control_detected(status, wrong.redirects, observations),
            'reason': reason}


def recording_check(client, ctx, receipts, negative=False):
    """Read a different real meeting's transcript after a real audio import."""
    import job_rows_fixtures as rows

    replacement = None
    if negative:
        status, made = client.call('POST', '/api/m/meetings/records', {
            'requestKey': str(uuid.uuid4()), 'title': 'Other synthetic recording'})
        if status not in (200, 201) or not made.get('meeting', {}).get('id'):
            raise RuntimeError('control meeting creation failed')
        replacement = made['meeting']['id']

    class WrongTranscript:
        redirects = 0

        def call(self, method, path, body=None, **kwargs):
            if method == 'GET' and path.startswith('/api/m/meetings/records/') and '/transcript?' in path:
                self.redirects += 1
                path = '/api/m/meetings/records/' + replacement + '/transcript?' + path.split('?', 1)[1]
            return client.call(method, path, body, **kwargs)

        def call_raw(self, *args, **kwargs):
            return client.call_raw(*args, **kwargs)

    before = list(receipts())
    observations = []
    real_judge = rows.judge_run

    def judge(run, ok, why=''):
        observations.append({'completed': run.get('state') == 'completed', 'resultPresent': bool(ok)})
        return real_judge(run, ok, why)

    wrong = WrongTranscript()
    context = {k: v for k, v in ctx.items() if k != 'import_result'}
    with patch.object(rows, 'judge_run', judge):
        status, reason = rows.job_recording_import(wrong if negative else client, context)
    after = list(receipts())
    if after[:len(before)] != before:
        raise RuntimeError('speech receipt history changed')
    fresh = [r for r in after[len(before):]
             if r.get('kind') == 'speech' and r.get('path') == '/v1/audio/transcriptions']
    detected = negative and bool(fresh) and control_detected(status, wrong.redirects, observations)
    return {'kind': 'meetings:meetings.recording-import', 'status': status,
            'control': negative, 'controlDetected': detected,
            'resultJudges': observations, 'wrongReads': wrong.redirects,
            'receipts': fresh, 'reason': reason}
