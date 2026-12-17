"""Evidence helpers for jobs on an already moved synthetic instance.

These helpers never boot a guest or count declarations as executions. A checker
control must first accept the completed job's real result, then reject a second
real read after the caller removes that result on the disposable copy.
Export and recording controls redirect a real read to another real resource;
they never fabricate a response or worker result.
"""
from pathlib import Path
from unittest.mock import patch
import hashlib
import sys
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / 'parity'))
import parity_core as core


def effect_pair(sql, run, query, wanted, remove, receipts=(), outbound=False):
    """Keep the same run and judge across both reads; never fabricate a result.

    Receipts must be collected by the caller within this job's observation
    window, excluding setup/discovery traffic. This function checks their
    presence, not their attribution to a particular request.
    """
    positive = core.judge_run(run, sql(query) == wanted)[0]
    receipt_ok = not outbound or bool(receipts)
    result = {'positive': positive, 'completed': run.get('state') == 'completed', 'runId': run.get('id'),
              'outbound': outbound, 'receiptCount': len(receipts),
              'receipts': list(receipts),
              'wrongResult': 'not-run', 'controlDetected': False, 'proven': False}
    if positive != core.PASS or not receipt_ok:
        return result
    sql(remove)
    negative = core.judge_run(run, sql(query) == wanted)[0]
    result.update(wrongResult=negative, controlDetected=negative == core.FAIL,
                  proven=negative == core.FAIL)
    return result


def effect_controls(sql, run, query, wanted, controls, receipts=(), outbound=False):
    """Test each conjunct independently, restoring the baseline between controls.

    Each named control supplies real mutation and restoration SQL. A failed
    baseline, missing receipt, ineffective mutation or unsuccessful restoration
    cannot qualify the combined result. SQL errors remain errors, not passes.
    The caller owns the disposable database and attribution of its receipts.
    """
    if not controls or len({name for name, _, _ in controls}) != len(controls):
        raise ValueError('controls need distinct names and at least one mutation')
    results = []
    for name, remove, restore in controls:
        attempted = False

        def execute(statement):
            nonlocal attempted
            if statement == remove:
                attempted = True
            return sql(statement)

        try:
            pair = effect_pair(execute, run, query, wanted, remove, receipts, outbound)
        finally:
            if attempted:
                sql(restore)
        restored = sql(query) == wanted
        pair.update(control=name, restored=restored,
                    proven=pair['proven'] and restored)
        results.append(pair)
        if not pair['proven']:
            break
    return {'proven': len(results) == len(controls) and all(r['proven'] for r in results),
            'controls': results}


def receipt_attribution(receipts, endpoint_id, run):
    """Judge a dedicated peer's SQL observations made while serving each request.

    The peer records all running jobs matching the fixture's exact queue, owner
    and resource parameters before sending its model response. An observation
    window or a caller-added run label alone is insufficient. The caller retains
    that query and its real rows alongside these receipts; this judge does not
    acquire database evidence itself. Discovery/setup requests are excluded by
    the caller before judging.
    """
    seen = set()
    kind = run.get('kind', '')
    # Match module-host's job_status::queue_name; API kinds use module:local.
    module, separator, local = kind.partition(':')
    queue = f'm-{hashlib.sha256(module.encode()).hexdigest()[:32]}.{local}' if separator and module else kind
    valid = bool(receipts) and bool(endpoint_id) and bool(run.get('id'))
    valid = valid and run.get('state') == 'completed' and bool(run.get('kind'))
    for receipt in receipts:
        key = receipt.get('seq')
        active = receipt.get('activeRunIds')
        rows = receipt.get('activeRows') or []
        valid = (valid and receipt.get('endpointId') == endpoint_id
                 and isinstance(key, int) and key > 0 and key not in seen
                 and active == [run.get('id')]
                 and len(rows) == 1 and rows[0].get('id') == run.get('id')
                 and rows[0].get('state') == 'running'
                 and rows[0].get('queue') == queue
                 and bool(receipt.get('activeQuery'))
                 and receipt.get('path') in ('/v1/chat/completions', '/v1/embeddings')
                 and bool(receipt.get('body_sha256')))
        seen.add(key)
    return {'proven': bool(valid), 'endpointId': endpoint_id,
            'modelRunId': run.get('id'), 'receiptCount': len(receipts),
            'receipts': list(receipts)}


def first_unproven(rows, proven, count=30):
    """F21 table order, deduplicating runtime aliases before assigning a share."""
    seen, result = set(), []
    for row in rows:
        for kind in row['runtimeKinds']:
            if kind in seen:
                continue
            seen.add(kind)
            if kind not in proven:
                result.append(kind)
    return result[:count]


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
