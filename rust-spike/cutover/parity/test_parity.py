"""Unit tests and negative controls for the parity runner core. No network, no VM."""
import copy
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402


class Checklist(unittest.TestCase):
    def test_every_manifest_module_and_job_kind_has_a_row(self):
        rows = {r.id for r in core.build_checklist()}
        for mid, m in core.manifests().items():
            if mid in ('workshop', 'food'):
                continue
            for key in m.get('jobs', {}):
                self.assertIn(f'job:{mid}:{key}', rows)

    def test_no_uncovered_kind_stays_on_the_checklist(self):
        # The module build was the only one, and Ben ruled it dropped (E8-1).
        self.assertEqual(core.uncovered_rows(core.build_checklist()), [])

    def test_the_six_ruled_drops_are_off_the_checklist(self):
        ids = {r.id for r in core.build_checklist()}
        for kind in ('module-build', 'platform.module-control', 'rls-probe',
                     'chat.purge-classifier-shadow-records', 'workflow.step.execute', 'workflow.step.deadletter'):
            self.assertNotIn(f'job:host:{kind}', ids)

    def test_archive_day_is_ported(self):
        self.assertEqual(core.load_dispositions()['chat.archive-day']['disposition'], 'ported')

    def test_negative_control_a_kind_marked_uncovered_is_reported(self):
        class Row:
            def __init__(self, id, fixture):
                self.id, self.disposition = id, {'fixture': fixture}
        rows = [Row('job:news:news-refresh', 'standin'), Row('job:news:news-revalidate', 'uncovered')]
        self.assertEqual([r.id for r in core.uncovered_rows(rows)], ['job:news:news-revalidate'])

    def test_every_fixture_row_has_a_control_and_a_stand_in_row(self):
        import phase8_jobs_linux as run
        import job_rows_fixtures as fx
        self.assertEqual(set(run.FIXTURE_ROWS), set(fx.core.JOB_ROWS) & set(run.FIXTURE_ROWS))
        for name, rows in run.CONTROLS.items():
            self.assertTrue(rows and rows <= set(run.FIXTURE_ROWS), name)

    def test_goals_memory_sync_row_is_registered_with_two_row_controls(self):
        import job_rows
        import phase8_jobs_linux as run
        self.assertIn('job:goals:goals-memory-sync', core.JOB_ROWS)
        self.assertEqual(set(run.ROW_CONTROLS), {'skip-enqueue', 'changed-briefing', 'facts-unguarded', 'notes-unguarded', 'heartbeat-unguarded', 'no-start-schedule', 'read-unguarded',
                                          'archive-off', 'reminder-not-delivered', 'no-dispatch', 'quiet-hours', 'source-off', 'nothing-planted'})
        self.assertTrue(set(run.ROW_CONTROLS.values()) <= set(core.JOB_ROWS))
        self.assertFalse(set(run.ROW_CONTROLS) & set(run.CONTROLS))

    def test_host_purge_kinds_report_under_their_rust_names(self):
        core.build_checklist(server_kinds=['host:ai.purge-audit-log', 'host:ai.purge-activity-detail',
                                           'host:diagnostics.log_purge', 'host:system.focus-judgment-purge'])

    def test_negative_control_unlisted_rust_host_name_fails_the_run(self):
        with self.assertRaises(AssertionError):
            core.build_checklist(server_kinds=['host:ai.purge-audit-log-typo'])

    def test_host_purge_rows_are_registered(self):
        import job_rows
        for q in ('ai-purge-audit-log', 'ai-purge-activity-detail', 'diagnostics.log_purge', 'system.focus-judgment-purge'):
            self.assertIn(f'job:host:{q}', core.JOB_ROWS)

    def test_export_rows_are_registered_and_ported(self):
        import job_rows
        disp = core.load_dispositions()
        for q in ('export.build', 'export.cleanup'):
            self.assertIn(f'job:host:{q}', core.JOB_ROWS)
            self.assertEqual(disp[q]['disposition'], 'ported')

    def test_negative_control_export_build_row_fails_when_the_file_lacks_a_row(self):
        import job_rows

        class Client:
            def call(self, method, path, body=None, timeout=60):
                if path == '/api/me/export':
                    return 202, {'jobId': 'j1'}
                if path.startswith('/api/me/export/status'):
                    return 200, {'status': 'ready'}
                if path.startswith('/api/me/export/download'):
                    return 200, '{"tasks": []}'
                return 201, {}
        ctx = {'sql': lambda q: ['u1']}
        real = (job_rows.job_runs, job_rows.wait_job)
        job_rows.job_runs = lambda client, kind=None: []
        job_rows.wait_job = lambda client, kind, before, **k: {'id': 'r', 'state': 'completed'}
        try:
            status, why = job_rows.job_export_build(Client(), ctx)
        finally:
            job_rows.job_runs, job_rows.wait_job = real
        self.assertEqual(status, core.FAIL)
        self.assertIn('lacked', why)

    def test_negative_control_export_cleanup_row_fails_when_the_file_survives(self):
        import job_rows

        class Client:
            """The sweep ran, but the job reads ready and the file still downloads."""
            def call(self, method, path, body=None, timeout=60):
                if path == '/api/me/export':
                    return 202, {'jobId': 'j1'}
                if path.startswith('/api/me/export/status'):
                    return 200, {'status': self.state}
                if path.startswith('/api/me/export/download'):
                    return 200, '{}'
                return 200, {}
            state = 'ready'

        client = Client()
        real = (job_rows.job_runs, job_rows.wait_job, job_rows.advance_schedule, job_rows._wait_export)
        job_rows.job_runs = lambda c, kind=None: []
        job_rows.wait_job = lambda c, kind, before, **k: {'id': 'r', 'state': 'completed'}
        job_rows.advance_schedule = lambda ctx, kind, deadline=60: None
        job_rows._wait_export = lambda c, job, want='ready', deadline=120: {'status': want}
        try:
            status, why = job_rows.job_export_cleanup(client, {'sql': lambda q: ['u1']})
        finally:
            job_rows.job_runs, job_rows.wait_job, job_rows.advance_schedule, job_rows._wait_export = real
        self.assertEqual(status, core.FAIL)
        self.assertIn('download was HTTP 200', why)

    def test_route_check_maps_rust_host_names_to_old_rows(self):
        class Server:
            def call(self, method, path):
                return 200, {'kinds': ['host:ai.purge-audit-log']}
        rows = core.build_checklist()
        self.assertEqual(core.check_server_kinds(Server(), rows), ['host:ai-purge-audit-log'])

    def test_negative_control_route_check_fails_on_an_unmapped_rust_name(self):
        class Server:
            def call(self, method, path):
                return 200, {'kinds': ['host:ai.purge-nothing']}
        with self.assertRaises(AssertionError):
            core.check_server_kinds(Server(), core.build_checklist())

    def test_host_queue_pattern_is_the_whole_queue_name(self):
        import job_rows
        self.assertEqual(job_rows.queue_like('host:ai.purge-audit-log'), "'ai.purge-audit-log'")

    def test_negative_control_server_kind_without_a_row_fails_the_run(self):
        with self.assertRaises(AssertionError):
            core.build_checklist(server_kinds=['tasks:a-kind-nobody-listed'])

    def test_negative_control_dropping_a_kind_from_the_data_drops_its_row(self):
        cl = json.loads(core.CLASSIFICATION.read_text())
        full = {r.id for r in core.build_checklist(classification=cl)}
        smaller = copy.deepcopy(cl)
        del smaller['manifestKinds']['news:news-refresh']
        kinds_in_manifest = {f'{m}:{k}' for m, mm in core.manifests().items() for k in mm.get('jobs', {})}
        self.assertIn('news:news-refresh', kinds_in_manifest)
        # The manifest still declares it, so the row survives and is flagged unclassified.
        rows = {r.id: r for r in core.build_checklist(classification=smaller)}
        self.assertIn('job:news:news-refresh', rows)
        self.assertEqual(rows['job:news:news-refresh'].fixture, 'unclassified')
        self.assertEqual(full, set(rows))


class Verdict(unittest.TestCase):
    def rows(self, *statuses):
        out = []
        for i, s in enumerate(statuses):
            r = core.Row(str(i), 's', 't')
            r.set(s)
            out.append(r)
        return out

    def test_exit_codes_are_distinct_and_fail_dominates(self):
        self.assertEqual(core.verdict(self.rows('pass', 'pass')), 'pass')
        self.assertEqual(core.verdict(self.rows('pass', 'incomplete')), 'incomplete')
        self.assertEqual(core.verdict(self.rows('incomplete', 'fail')), 'fail')
        self.assertEqual(len(set(core.EXIT.values())), 3)

    def test_unrun_rows_are_incomplete_never_pass(self):
        self.assertEqual(core.verdict(core.build_checklist()), 'incomplete')


class FakeClient:
    """Stands in for the HTTP client in logic tests only. Live proof never uses it."""

    def __init__(self, today):
        self.today = today

    def call(self, method, path, body=None, timeout=60):
        if path == '/api/shell':
            return 200, self.today(body)
        return 201, {}


class Chat(unittest.TestCase):
    def test_chat_tools_stays_open_without_a_model_fixture(self):
        row = core.Row('chat-tools', 'chat', 't')
        core.run_chat(FakeClient(lambda b: {}), row)
        self.assertEqual(row.status, 'incomplete')


class Today(unittest.TestCase):
    GOOD = {'before': {'headline': 'ALL CLEAR TODAY', 'lede': 'Nothing', 'text': 'ALL CLEAR TODAY', 'quietLine': True},
            'after': {'headline': '1 THING', 'lede': 'One priority', 'text': '1 THING', 'quietLine': False},
            'rail': True, 'doseSaved': True, 'checkinSaved': True}

    def verdict(self, **change):
        obs = {k: (dict(v) if isinstance(v, dict) else v) for k, v in self.GOOD.items()}
        for k, v in change.items():
            if isinstance(v, dict):
                obs[k].update(v)
            else:
                obs[k] = v
        row = core.Row('today-real', 'today', 't')
        core.judge_today(row, obs)
        return row.status

    def test_real_today_with_working_wellness_passes(self):
        self.assertEqual(self.verdict(), 'pass')

    def test_negative_control_sample_text_fails(self):
        self.assertEqual(self.verdict(after={'text': 'A LIGHT DAY'}), 'fail')
        self.assertEqual(self.verdict(before={'text': 'Plan the garden beds'}), 'fail')

    def test_negative_control_screen_that_ignores_new_data_fails(self):
        self.assertEqual(self.verdict(after={'headline': 'ALL CLEAR TODAY', 'lede': 'Nothing'}), 'fail')

    def test_negative_control_quiet_line_still_showing_fails(self):
        self.assertEqual(self.verdict(after={'quietLine': True}), 'fail')

    def test_negative_control_missing_rail_fails(self):
        self.assertEqual(self.verdict(rail=False), 'fail')

    def test_negative_control_button_that_saves_no_dose_fails(self):
        self.assertEqual(self.verdict(doseSaved=False), 'fail')

    def test_negative_control_button_that_saves_no_checkin_fails(self):
        self.assertEqual(self.verdict(checkinSaved=False), 'fail')

    def test_no_browser_run_is_incomplete_not_pass(self):
        row = core.Row('today-real', 'today', 't')
        core.run_today(FakeClient(None), row)
        self.assertEqual(row.status, 'incomplete')
        row = core.Row('today-real', 'today', 't')
        core.run_today(FakeClient(None), row, lambda marker: None)
        self.assertEqual(row.status, 'incomplete')

    def test_negative_control_results_from_another_run_fail(self):
        row = core.Row('today-real', 'today', 't')
        core.run_today(FakeClient(None), row, lambda marker: dict(self.GOOD, marker='old-run'))
        self.assertEqual(row.status, 'fail')

    def test_results_from_this_run_pass(self):
        row = core.Row('today-real', 'today', 't')
        core.run_today(FakeClient(None), row, lambda marker: dict(self.GOOD, marker=marker))
        self.assertEqual(row.status, 'pass')

    def test_browser_crash_fails(self):
        def boom(marker):
            raise RuntimeError('x')
        row = core.Row('today-real', 'today', 't')
        core.run_today(FakeClient(None), row, boom)
        self.assertEqual(row.status, 'fail')

    def test_missing_observations_fail(self):
        row = core.Row('today-real', 'today', 't')
        core.run_today(FakeClient(None), row, lambda marker: {'errors': ['x']})
        self.assertEqual(row.status, 'fail')


class Signin(unittest.TestCase):
    def client(self, wrong, signed_out_today=401):
        class C:
            def call(_, method, path, body=None, timeout=60):
                if path == '/api/shell':
                    return signed_out_today, {}
                if path.endswith('sign-in/email') and body['password'].endswith('x'):
                    return wrong, {}
                return 200, {}
        return C()

    def run_row(self, **kw):
        row = core.Row('signin', 'auth', 't')
        core.run_signin(self.client(**kw), row, {'email': 'a@example.test', 'password': 'pw'})
        return row.status

    def test_good_flow_passes(self):
        self.assertEqual(self.run_row(wrong=401), 'pass')

    def test_negative_control_wrong_password_accepted_fails(self):
        self.assertEqual(self.run_row(wrong=200), 'fail')

    def test_negative_control_server_error_is_not_a_refusal(self):
        self.assertEqual(self.run_row(wrong=500), 'fail')

    def test_negative_control_session_survives_sign_out_fails(self):
        self.assertEqual(self.run_row(wrong=401, signed_out_today=200), 'fail')


class RestoreAndSharing(unittest.TestCase):
    A, R = (core.ANSWERED, ''), (core.REFUSED, 'x')

    def sharing(self, *probes):
        row = core.Row('phone-sharing', 'access', 't')
        return core.judge_sharing(row, *probes).status

    def test_sharing_passes_refused_answered_refused(self):
        self.assertEqual(self.sharing(self.R, self.A, self.R), 'pass')

    def test_negative_control_sharing_never_on_fails(self):
        self.assertEqual(self.sharing(self.R, self.R, self.R), 'fail')

    def test_reachable_while_off_fails(self):
        self.assertEqual(self.sharing(self.A, self.A, self.R), 'fail')
        self.assertEqual(self.sharing(self.R, self.A, self.A), 'fail')

    def test_restore_follows_the_screen_run_exit(self):
        row = core.Row('restore-second-vm', 'backup', 't')
        self.assertEqual(core.judge_restore(row, 0).status, 'pass')
        self.assertEqual(core.judge_restore(row, 1, 'timeout').status, 'fail')


class ScriptedClient:
    """Answers each call from a queue. Logic tests only; live proof uses the real server."""

    def __init__(self, answers):
        self.answers, self.calls = list(answers), []

    def call(self, method, path, body=None, timeout=60):
        self.calls.append((method, path, body))
        return self.answers.pop(0)


class OptionalProbes(unittest.TestCase):
    def rows(self, mid):
        return [core.Row(f'module:{mid}:read', 'modules', 'r'), core.Row(f'module:{mid}:write', 'modules', 'w')]

    def test_every_optional_module_has_a_probe_with_read_back(self):
        for mid in core.OPTIONAL:
            self.assertIn(mid, core.PROBES)
            self.assertEqual({'write', 'back', 'read'}, set(core.PROBES[mid]))

    def test_write_passes_only_when_the_read_shows_it(self):
        rows = self.rows('news')
        core.run_probe(ScriptedClient([(200, []), (201, {}), (200, [])]), rows, 'news')
        self.assertEqual([r.status for r in rows], ['pass', 'fail'])
        self.assertIn('did not show', rows[1].reason)

    def test_write_passes_when_read_back_shows_the_marker(self):
        rows = self.rows('news')

        class Echo(ScriptedClient):
            def call(self, method, path, body=None, timeout=60):
                self.calls.append((method, path, body))
                if method == 'POST':
                    self.seen = body['key']
                    return 201, {}
                return 200, [{'key': getattr(self, 'seen', '')}]
        core.run_probe(Echo([]), rows, 'news')
        self.assertEqual([r.status for r in rows], ['pass', 'pass'])

    def test_rejected_write_fails(self):
        rows = self.rows('finance')
        core.run_probe(ScriptedClient([(200, []), (400, {'error': 'no'})]), rows, 'finance')
        self.assertEqual(rows[1].status, 'fail')


class SetupWrites(unittest.TestCase):
    """Part 6n rows. Scripted answers test the judging; the real server answers in the VM run."""
    MAIL = {'username': 'probe@greenmail.test', 'password': 'probe-pw'}

    def row(self):
        return core.Row('r', 'modules', 't')

    def test_no_setup_stays_incomplete_not_failed(self):
        for fn, arg in ((core.run_notes_write, None), (core.run_mail_write, None)):
            r = self.row()
            fn(ScriptedClient([]), r, arg)
            self.assertEqual(r.status, 'incomplete')

    def test_notes_passes_only_when_the_folder_reads_back(self):
        r = self.row()
        core.run_notes_write(ScriptedClient([(200, {'path': None}), (200, {}), (200, {'path': '/a/b'})]), r, '/a/b')
        self.assertEqual(r.status, 'pass')
        r = self.row()
        core.run_notes_write(ScriptedClient([(200, {'path': None}), (200, {}), (200, {'path': None})]), r, '/a/b')
        self.assertEqual(r.status, 'fail')

    def test_notes_clears_a_matching_saved_folder_before_saving(self):
        client = ScriptedClient([(200, {'path': '/a/b'}), (200, {}), (200, {}), (200, {'path': '/a/b'})])
        r = self.row()
        core.run_notes_write(client, r, '/a/b')
        self.assertEqual(r.status, 'pass')
        self.assertEqual(client.calls[1][2], {'path': None})

    def test_negative_control_missing_notes_folder_fails(self):
        r = self.row()
        core.run_notes_write(ScriptedClient([(200, {'path': None}), (400, {'error': 'Path does not exist or cannot be resolved'})]), r, '/a/b')
        self.assertEqual(r.status, 'fail')

    def test_mail_needs_the_account_in_the_list_and_no_password(self):
        listed = {'accounts': [{'id': 'x', 'providerId': 'imap-proton', 'status': 'active', 'hasSecret': True}]}
        r = self.row()
        core.run_mail_write(ScriptedClient([(201, {'account': {'id': 'x'}}), (200, listed)]), r, self.MAIL)
        self.assertEqual(r.status, 'pass')
        r = self.row()
        core.run_mail_write(ScriptedClient([(201, {'account': {'id': 'x'}}), (200, {'accounts': []})]), r, self.MAIL)
        self.assertEqual(r.status, 'fail')
        leak = {'accounts': [dict(listed['accounts'][0], note='probe-pw')]}
        r = self.row()
        core.run_mail_write(ScriptedClient([(201, {'account': {'id': 'x'}}), (200, leak)]), r, self.MAIL)
        self.assertEqual(r.status, 'fail')

    def test_negative_control_wrong_mail_password_fails(self):
        r = self.row()
        core.run_mail_write(ScriptedClient([(400, {'error': 'The mail server rejected the supplied username/password'})]), r, self.MAIL)
        self.assertEqual(r.status, 'fail')
        self.assertIn('rejected', r.reason)

    def test_web_row_needs_page_text_not_just_http_200(self):
        page = {'documents': [{'text': 'Example Domain'}], 'trace': {'documents': [{'status': 200}]}}
        r = self.row()
        core.run_web_read(ScriptedClient([(200, page)]), r)
        self.assertEqual(r.status, 'pass')
        r = self.row()
        core.run_web_read(ScriptedClient([(200, {'documents': [], 'trace': {'documents': [{'status': 'skipped', 'reason': 'blocked'}]}})]), r)
        self.assertEqual((r.status, 'blocked' in r.reason), ('fail', True))
        r = self.row()
        core.run_web_read(ScriptedClient([(200, {'documents': [{'text': 'other'}], 'trace': {'documents': []}})]), r)
        self.assertEqual(r.status, 'fail')

    def test_web_row_is_titled_read_only(self):
        titles = {r.id: r.title for r in core.build_checklist()}
        self.assertIn('read-only', titles['module:web:write'])


class FakeJobClient:
    """Stands in for the server: plants tasks, queues one run, answers the status route."""
    def __init__(self, applies=True, state='completed'):
        self.applies, self.state, self.runs, self.status = applies, state, [], 'todo'

    def call(self, method, path, body=None, timeout=60):
        if method == 'POST' and path.endswith('/tasks'):
            return 201, {'task': {'id': 't1'}}
        if method == 'POST' and path.endswith('/deferred-status'):
            self.runs.append({'id': 'j1', 'kind': 'tasks:tasks-deferred-status', 'state': self.state, 'attempts': 1, 'failureCode': None})
            if self.applies:
                self.status = body['status']
            return 202, {'jobId': 'j1'}
        if method == 'GET' and path.startswith('/api/jobs/status'):
            return 200, {'kinds': ['tasks:tasks-deferred-status'], 'runs': list(self.runs)}
        if method == 'GET' and '/tasks/t1' in path:
            return 200, {'task': {'status': self.status}}
        return 404, {}


class JobRowTests(unittest.TestCase):
    def test_row_passes_when_the_task_holds_the_status(self):
        self.assertEqual(core.job_tasks_deferred_status(FakeJobClient(), {})[0], core.PASS)

    def test_negative_control_completed_with_result_missing_fails(self):
        status, why = core.job_tasks_deferred_status(FakeJobClient(applies=False), {})
        self.assertEqual(status, core.FAIL)
        self.assertIn('result is missing', why)

    def test_negative_control_failed_run_fails(self):
        self.assertEqual(core.job_tasks_deferred_status(FakeJobClient(state='failed'), {})[0], core.FAIL)

    def test_negative_control_route_error_fails_the_run(self):
        class Broken:
            def call(self, *a, **k):
                return 500, {}
        with self.assertRaises(AssertionError):
            core.server_job_kinds(Broken())

    def test_server_kind_without_a_row_raises(self):
        class Odd:
            def call(self, *a, **k):
                return 200, {'kinds': ['tasks:never-heard-of-it'], 'runs': []}
        with self.assertRaises(AssertionError):
            core.check_server_kinds(Odd(), core.build_checklist())

    def test_run_jobs_marks_the_registered_row_and_leaves_others_incomplete(self):
        rows = core.build_checklist()
        core.run_jobs(rows, FakeJobClient(), {})
        by = {r.id: r for r in rows}
        self.assertEqual(by['job:tasks:tasks-deferred-status'].status, core.PASS)
        self.assertEqual(by['job:host:chat.voice-request'].status, core.INCOMPLETE)


import job_rows  # noqa: E402


class FakeSql:
    """Records statements and answers them from a canned map (first matching fragment wins)."""
    def __init__(self, answers=None):
        self.seen, self.answers = [], answers or {}

    def __call__(self, statement):
        self.seen.append(statement)
        for fragment, reply in self.answers.items():
            if fragment in statement:
                return reply
        return []


class ClockRowTests(unittest.TestCase):
    def test_queue_pattern_uses_the_part_after_the_module(self):
        self.assertEqual(job_rows.queue_like('tasks:tasks-recurrence'), "'%.tasks-recurrence'")

    def test_schedule_is_made_due_once_it_exists(self):
        sql = FakeSql({'SELECT count(*)': ['1']})
        job_rows.advance_schedule({'sql': sql}, 'backtrack:backtrack.upkeep', deadline=5)
        self.assertTrue(any(x.startswith('UPDATE moss_queue.schedules SET next_at') for x in sql.seen))

    def test_negative_control_missing_schedule_raises_and_moves_nothing(self):
        sql = FakeSql({'SELECT count(*)': ['0']})
        with self.assertRaises(AssertionError):
            job_rows.advance_schedule({'sql': sql}, 'backtrack:backtrack.upkeep', deadline=1)
        self.assertFalse(any(x.startswith('UPDATE') for x in sql.seen))

    def test_delayed_job_is_released_only_when_one_is_queued(self):
        sql = FakeSql({'SELECT count(*)': ['0']})
        with self.assertRaises(AssertionError):
            job_rows.release_delayed({'sql': sql}, 'people:person-index', deadline=1)

    def test_mail_rows_are_incomplete_without_a_mail_server(self):
        for fn in (job_rows.job_email_monitor, job_rows.job_email_refresh_sweep):
            self.assertEqual(fn(FakeJobClient(), {'sql': FakeSql(), 'mail': None})[0], core.INCOMPLETE)

    def test_declared_only_wellness_reminder_is_never_queued_in_any_source(self):
        import re
        root = core.ROOT
        hits = []
        for base in ('packages', 'apps', 'modules'):
            for f in (root / base).rglob('*'):
                if f.suffix not in ('.ts', '.tsx', '.rs') or any(x in f.parts for x in ('node_modules', 'dist', 'target')):
                    continue
                if f.name.endswith(('.test.ts', '.test.tsx')) or 'tests' in f.parts:
                    continue
                text = f.read_text(errors='ignore')
                for m in re.finditer(r'WELLNESS_MEDICATION_REMINDER_QUEUE|wellness-medication-reminder', text):
                    hits.append(f'{f.relative_to(root)}:{text.count(chr(10), 0, m.start()) + 1}')
        # The declaration and its export are the only mentions; a send or handler would add another file.
        self.assertEqual(sorted({h.rsplit(':', 1)[0] for h in hits}),
                         ['packages/wellness/src/index.ts', 'packages/wellness/src/manifest.ts'], hits)

    def test_negative_control_a_queued_reminder_would_show_up_in_the_scan(self):
        import re
        self.assertTrue(re.search(r'WELLNESS_MEDICATION_REMINDER_QUEUE|wellness-medication-reminder', 'sendJob(boss, WELLNESS_MEDICATION_REMINDER_QUEUE, p)'))

    def test_declared_only_and_direct_call_rows_pass_only_while_nothing_is_queued(self):
        for rid, kind in (('job:wellness:wellness-medication-reminder', 'wellness:wellness-medication-reminder'),
                          ('job:calendar:calendar-cache-evict-event', 'calendar:calendar-cache-evict-event')):
            self.assertEqual(core.JOB_ROWS[rid](FakeJobClient(), {'sql': FakeSql({'SELECT count(*)': ['0']})})[0], core.PASS, rid)
            self.assertEqual(core.JOB_ROWS[rid](FakeJobClient(), {'sql': FakeSql({'SELECT count(*)': ['1']})})[0], core.FAIL, rid)

    def test_every_row_that_cannot_run_says_why(self):
        for rid in ('job:people:sync-person-memory', 'job:notes:notes.sync', 'job:connectors:calendar-monitor',
                    'job:connectors:google-sync-sweep',
                    'job:meetings:meetings.recording-notice'):
            status, why = core.JOB_ROWS[rid](FakeJobClient(), {})
            self.assertEqual(status, core.INCOMPLETE, rid)
            self.assertGreater(len(why), 20, rid)


class RecordingNoticeRow(unittest.TestCase):
    def test_model_row_reaches_recording_control_for_owner(self):
        from unittest.mock import patch
        import job_rows_standins as row
        with patch.object(row.core, 'install_optional', return_value=[]), \
             patch('job_rows_fixtures._plant_model_route'), \
             patch.object(row.time, 'sleep'), \
             patch.object(row, '_notice_jobs', return_value=set()), \
             patch.object(row, '_make_meeting', return_value='meeting'), \
             patch.object(row, '_read_recording', return_value=(500, {})):
            status, reason = row.job_meetings_recording_notice(object(), {
                'fx': {'modelPort': 5394}, 'sql': lambda sql: ['owner-id']})
        self.assertEqual(status, core.FAIL)
        self.assertIn('no-reading summary', reason)
        self.assertIn('HTTP 500', reason)

    def test_plain_job_run_leaves_the_row_incomplete_and_says_why(self):
        status, why = core.JOB_ROWS['job:meetings:meetings.recording-notice'](FakeJobClient(), {})
        self.assertEqual(status, core.INCOMPLETE)
        self.assertGreater(len(why), 20)

    def test_row_needs_the_model_fixture(self):
        import job_rows_standins as si
        status, why = si.job_meetings_recording_notice(FakeJobClient(), {'fx': None})
        self.assertEqual(status, core.INCOMPLETE)
        self.assertIn('model fixture', why)

    def test_fixture_reads_a_recording_with_a_doubtful_side_and_cites_the_transcript(self):
        import json
        import sys
        sys.path.insert(0, str(core.ROOT / 'rust-spike/cutover/fixtures'))
        import fixtures
        data = {'meetingId': 'm1', 'notesRevision': 0, 'personalNotes': '',
                'segments': [{'meetingId': 'm1', 'segmentId': 's1', 'revision': 1, 'text': 'talk about the wind'}]}
        prompt = 'Reply with one JSON object and nothing else. Its keys are exactly overview\nPermitted type IDs: ["work-meeting","brain-dump","other"]\nexternalData (escaped JSON):\n' + json.dumps(data)
        answer = json.loads(fixtures.meeting_summary_answer(prompt))
        self.assertEqual(answer['decisions'][0]['evidence'][0]['segmentId'], 's1')
        self.assertEqual(answer['recording']['typeId'], 'brain-dump')
        self.assertLess(answer['recording']['confidence'], 0.8)
        self.assertEqual(set(answer['recording']), {'title', 'typeId', 'side', 'confidence', 'reason', 'ideaGroups'})
        # A transcript with the marker word, or a prompt for a plain meeting, gets no reading.
        data['segments'][0]['text'] = 'talk ' + fixtures.NO_READING_WORD
        self.assertNotIn('recording', json.loads(fixtures.meeting_summary_answer(prompt.split('externalData')[0] + 'externalData (escaped JSON):\n' + json.dumps(data))))
        plain = prompt.replace('Permitted type IDs: ["work-meeting","brain-dump","other"]\n', '')
        self.assertNotIn('recording', json.loads(fixtures.meeting_summary_answer(plain)))


class ModelStandIn(unittest.TestCase):
    def test_model_answers_then_refuses_once_stopped(self):
        import json
        import urllib.error
        import urllib.request
        import proof_fixtures
        m = proof_fixtures.Model()
        body = json.dumps({'model': 'x', 'messages': [{'role': 'user', 'content': 'Write one cumulative summary'}]}).encode()
        url = f'http://127.0.0.1:{m.port}/v1/chat/completions'
        ask = lambda: urllib.request.urlopen(urllib.request.Request(url, body, {'Content-Type': 'application/json'}), timeout=3).read()
        self.assertIn(b'fixture summary', ask())
        m.up = False
        with self.assertRaises(urllib.error.URLError):
            ask()

    def test_negative_control_stop_model_targets_only_the_model_rows(self):
        import phase8_jobs_linux as run
        self.assertEqual(run.CONTROLS['stop-model'], {'job:host:chat.summarize-conversation', 'job:host:chat.embed-turn', 'job:host:chat.extract-facts', 'job:host:integrations.classifier-prepare', 'job:host:chat.heartbeat-beat', 'job:host:chat.scheduled-read', 'job:notes:notes.sync'})

class StandInRows(unittest.TestCase):
    """The part 6s rows against a fake server. Each control must fail its row for its own reason."""

    class Server:
        def __init__(self, saves=True, login=201):
            self.saves, self.login, self.runs, self.subject = saves, login, [], None

        def call(self, method, path, body=None, timeout=60):
            if path.endswith('/imap/connect'):
                return self.login, ({'account': {'id': 'a1'}} if self.login == 201 else {'error': 'no'})
            if path == '/api/m/connectors/accounts':
                return 200, {'accounts': [{'id': 'a1', 'lastSyncFinishedAt': 'x', 'lastSyncStatus': 'success'}]}
            if path.startswith('/api/m/email/messages'):
                return 200, {'messages': [{'subject': self.subject}] if self.saves and self.subject else []}
            if path.startswith('/api/jobs/status'):
                return 200, {'kinds': [], 'runs': list(self.runs)}
            return 404, {}

    def run_row(self, row, server, negative=None, stops=None):
        import job_rows_standins as si
        from unittest import mock

        def send(ctx, subject):
            server.subject = subject
            server.runs.append({'id': 'r%d' % len(server.runs), 'kind': 'k', 'state': 'completed', 'attempts': 1, 'failureCode': None})
        ctx = {'sql': FakeSql({'count(*)': ['1']}), 'mail': {'username': 'u@x', 'password': 'p'}, 'negative': negative, 'si': {}}
        with mock.patch.object(si, '_send_mail', send), mock.patch.object(si.time, 'sleep', lambda s: None), \
                mock.patch.object(si, '_control', lambda path, line='': (stops.append(path) if stops is not None else None)), \
                mock.patch.object(si, 'advance_schedule', lambda c, k: None), \
                mock.patch.object(si, '_poll', lambda what, check, deadline=120: check()), \
                mock.patch.object(si.core, 'wait_job', lambda c, k, b, j=None, deadline=180: server.runs[-1]):
            si.wait_job = si.core.wait_job
            try:
                return row(server, ctx)
            except AssertionError as e:
                return core.FAIL, str(e)

    def test_imap_sync_passes_when_the_planted_message_is_saved(self):
        import job_rows_standins as si
        self.assertEqual(self.run_row(si.job_imap_sync, self.Server())[0], core.PASS)

    def test_negative_control_message_never_saved_fails_the_row(self):
        import job_rows_standins as si
        status, why = self.run_row(si.job_imap_sync, self.Server(saves=False))
        self.assertEqual(status, core.FAIL)
        self.assertIn('result is missing', why)

    def test_negative_control_wrong_mail_password_fails_the_row(self):
        import job_rows_standins as si
        self.assertEqual(self.run_row(si.job_imap_sync, self.Server(login=401))[0], core.FAIL)

    def test_negative_control_stopped_mail_server_is_asked_for_after_the_marker(self):
        import job_rows_standins as si
        stops = []
        self.run_row(si.job_imap_sync, self.Server(saves=False), 'stop-greenmail', stops)
        self.assertEqual(stops, ['/stop/mail'])

    def test_every_row_has_a_check_and_the_plaid_rows_fail_without_a_bank(self):
        import job_rows_standins as si
        self.assertEqual(len(si.STANDIN_ROWS), 14)
        self.assertTrue(all(callable(f) for f in si.STANDIN_ROWS.values()))

        class Empty:
            def call(self, method, path, body=None, **kw):
                return 200, {'transactions': []}

        ctx = {'si': {'plaidPrivate': 'plaid-private-x'}}
        self.assertEqual(si.STANDIN_ROWS['job:finance:finance.sync-run'](Empty(), ctx)[0], core.FAIL)

    def test_plaid_row_fails_when_the_keys_form_refuses_the_save(self):
        import job_rows_standins as si

        class Refuses:
            def call(self, method, path, body=None, **kw):
                return 403, {}

        ctx = {'si': {'plaidId': 'a', 'plaidSecret': 'b', 'plaidPrivate': 'p'}}
        self.assertEqual(si.job_finance_connect_poll(Refuses(), ctx)[0], core.FAIL)

    def test_refresh_account_row_is_incomplete_without_a_google_half(self):
        import job_rows_standins as si
        self.assertEqual(si.job_email_refresh_account(None, {'si': {}})[0], core.INCOMPLETE)


class GoogleWorld:
    """A small model of the server and the Google stand-in for the sweep and monitor rows. It restarts a failed sync
    on a sweep, saves a health record on a monitor run and fails a revoked sign-in, so the rows' checks can be run
    in-process. Each flag breaks one behaviour, for the negative controls."""
    def __init__(self, sweep_restarts=True, revoked_loses_events=False, monitor_ignores_revoke=False, leak_to_other=False, restart_auth_error=False):
        self.flags = (sweep_restarts, revoked_loses_events, monitor_ignores_revoke, leak_to_other)
        self.restart_auth_error = restart_auth_error
        self.cal, self.revoked, self.runs, self.prefs, self.n = [], set(), [], {}, 0
        self.users = {}

    def client(self, name):
        w = self

        class C:
            def call(c, method, path, body=None, **kw):
                return w.handle(name, method, path, body)
        u = self.users.setdefault(name, {'acct': None, 'saved': set(), 'code': None, 'uid': f'uid-{name}'})
        c = C()
        c.uid = u['uid']
        return c

    def sync(self, name):
        u = self.users[name]
        if u['code'] in self.revoked and not self.flags[2] or (u['code'] in self.revoked and self.flags[1]):
            u['acct'].update(lastSyncStatus='failed', lastSyncError='auth-error')
            if self.flags[1]:
                u['saved'] = set()
            return
        u['saved'] = set(self.cal)
        u['acct'].update(lastSyncStatus='success', lastSyncError=None)
        self.run('connectors:google-sync')

    def run(self, kind):
        self.n += 1
        self.runs.append({'id': f'r{self.n}', 'kind': kind, 'state': 'completed', 'attempts': 1, 'failureCode': None})

    def handle(self, name, method, path, body):
        u = self.users[name]
        if path.endswith('/google/authorize'):
            return 200, {'authUrl': 'https://x/?state=s1'}
        if path.endswith('/google/complete'):
            u['code'] = body['redirectUrl'].split('code=')[1].split('&')[0]
            u['acct'] = {'id': f'acct-{name}', 'status': 'active', 'lastSyncStatus': None, 'lastSyncError': None}
            self.sync(name)
            return 201, {'account': {'id': u['acct']['id']}}
        if method == 'GET' and path.endswith('/connectors/accounts'):
            return 200, {'accounts': [u['acct']] if u['acct'] else []}
        if method in ('PATCH', 'PUT'):
            return 200, {}
        if path.endswith('/google/sync'):
            self.sync(name)
            return 202, {}
        if path.endswith('/calendar/events'):
            return 200, {'events': [{'title': x} for x in sorted(u['saved'])]}
        if path.startswith('/api/jobs/status'):
            kind = path.split('kind=')[1].split('&')[0] if 'kind=' in path else None
            return 200, {'kinds': [], 'runs': [r for r in self.runs if kind in (None, r['kind'])]}
        return 404, {}

    def stand(self, ctx, name, line):
        word, _, rest = line.partition(' ')
        if word == 'event':
            self.cal.append(rest.rsplit(' ', 1)[0])
        elif word == 'revoke-code':
            self.revoked.add(rest)

    def advance(self, ctx, kind):
        for name, u in self.users.items():
            if not u['acct']:
                continue
            if kind == 'connectors:google-sync-sweep':
                a = u['acct']
                if a['lastSyncStatus'] == 'failed' and (a['lastSyncError'] != 'auth-error' or self.restart_auth_error) and self.flags[0]:
                    self.sync(name)
            else:
                dead = u['code'] in self.revoked and not self.flags[2]
                owner = u['uid'] if not (self.flags[3] and name != 'A') else self.users['A']['uid']
                self.prefs[u['acct']['id']] = f'{owner}|{{"status": "{"gap" if dead else "ok"}", "lastRunAt": "t", "planned": 0, "created": 0}}'
        self.run(kind)

    def sql(self, stmt):
        import re
        m = re.search(r"UPDATE app.connector_accounts SET last_sync_status = 'failed', last_sync_error = '([^']+)' WHERE id = '([^']+)'", stmt)
        if m:
            for u in self.users.values():
                if u['acct'] and u['acct']['id'] == m.group(2):
                    u['acct'].update(lastSyncStatus='failed', lastSyncError=m.group(1))
            return []
        if stmt.startswith('DELETE FROM app.preferences'):
            self.prefs.clear()
            return []
        m = re.search(r"connector\.([^.]+)\.monitor_status", stmt)
        if stmt.startswith('SELECT') and m:
            return [self.prefs[m.group(1)]] if m.group(1) in self.prefs else []
        if 'owner_user_id::text FROM app.connector_accounts' in stmt:
            return ['uid-A']
        return ['1']


class GoogleRows(unittest.TestCase):
    def run_row(self, row, world):
        import job_rows_standins as si
        from unittest import mock
        owner = world.client('A')

        def second(ctx):
            return world.client('B'), 'uid-B'
        ctx = {'sql': world.sql, 'si': {'googleId': 'i', 'googleSecret': 's'}}
        with mock.patch.object(si, '_stand', world.stand), mock.patch.object(si, '_second_account', second), \
                mock.patch.object(si, 'advance_schedule', world.advance), mock.patch.object(si.time, 'sleep', lambda s: None), \
                mock.patch.object(si, '_poll', lambda what, check, deadline=120: check()), \
                mock.patch.object(si, 'wait_job', lambda c, k, b, j=None, deadline=180: world.runs[-1]), \
                mock.patch.object(si, 'marker', lambda tag, n=[0]: n.__setitem__(0, n[0] + 1) or f'M{n[0]}-{tag}'):
            return row(owner, ctx)

    def test_sweep_row_passes_on_a_world_that_restarts_failed_syncs_and_fails_a_revoked_one(self):
        import job_rows_standins as si
        self.assertEqual(self.run_row(si.job_google_sweep, GoogleWorld()), (core.PASS, ''))

    def test_negative_control_sweep_that_never_restarts_fails_the_row(self):
        import job_rows_standins as si
        status, why = self.run_row(si.job_google_sweep, GoogleWorld(sweep_restarts=False))
        self.assertEqual(status, core.FAIL)
        self.assertIn('result is missing', why)

    def test_negative_control_revoked_account_losing_events_fails_the_row(self):
        import job_rows_standins as si
        self.assertEqual(self.run_row(si.job_google_sweep, GoogleWorld(revoked_loses_events=True))[0], core.FAIL)

    def test_negative_control_sweep_restarting_a_refused_sign_in_fails_the_row(self):
        import job_rows_standins as si
        status, why = self.run_row(si.job_google_sweep, GoogleWorld(restart_auth_error=True))
        self.assertEqual(status, core.FAIL)
        self.assertIn('refused sign-in', why)

    def test_monitor_row_passes_with_a_record_per_owner(self):
        import job_rows_standins as si
        self.assertEqual(self.run_row(si.job_calendar_monitor, GoogleWorld()), (core.PASS, ''))

    def test_negative_control_revoked_account_reading_ok_fails_the_monitor_row(self):
        import job_rows_standins as si
        status, why = self.run_row(si.job_calendar_monitor, GoogleWorld(monitor_ignores_revoke=True))
        self.assertEqual(status, core.FAIL)
        self.assertIn('revoked account record', why)

    def test_negative_control_record_saved_under_the_wrong_person_fails_the_monitor_row(self):
        import job_rows_standins as si
        self.assertEqual(self.run_row(si.job_calendar_monitor, GoogleWorld(leak_to_other=True))[0], core.FAIL)


class StandInVerdict(unittest.TestCase):
    ROWS = [{'id': i, 'status': core.PASS} for i in ('job:connectors:imap-sync', 'job:connectors:email-refresh-imap', 'job:host:notifications.digest.compose')]

    def test_release_passes_when_the_mail_rows_pass(self):
        import phase8_standins_linux as run
        self.assertEqual(run.judge('release', self.ROWS + [{'id': 'job:host:connectors.email-refresh-account', 'status': core.PASS}], [], None)[0], core.PASS)

    def test_negative_control_a_leaked_secret_fails_the_run(self):
        import phase8_standins_linux as run
        import standins_host as host
        found = host.leaks(['s3cret-value'], {'jobs': 'payload {"password": "s3cret-value"}', 'clean': 'nothing'})
        self.assertEqual(found, ['jobs'])
        self.assertEqual(run.judge('release', self.ROWS, found, None)[0], core.FAIL)

    def test_negative_control_control_run_needs_exactly_its_rows_to_fail(self):
        import phase8_standins_linux as run
        import job_rows_standins as si
        rows = [{'id': i, 'status': core.FAIL} for i in si.MAIL_ROWS] + [{'id': 'job:host:connectors.email-refresh-account', 'status': core.INCOMPLETE}]
        self.assertEqual(run.judge('release', rows, [], 'stop-greenmail')[0], core.FAIL)
        wider = rows + [{'id': 'job:connectors:google-sync', 'status': core.FAIL}]
        self.assertEqual(run.judge('release', wider, [], 'stop-greenmail')[0], core.INCOMPLETE)
        none_failed = [{'id': i, 'status': core.PASS} for i in si.MAIL_ROWS]
        self.assertEqual(run.judge('release', none_failed, [], 'stop-greenmail')[0], core.INCOMPLETE)

    def test_a_chosen_row_set_is_judged_alone(self):
        import phase8_standins_linux as run
        apply_row = 'job:calendar:calendar-day-plan-apply'
        rows = [{'id': apply_row, 'status': core.PASS}]
        self.assertEqual(run.judge('debug', rows, [], None, {apply_row})[0], core.PASS)
        self.assertEqual(run.judge('debug', rows, [], None)[0], core.INCOMPLETE)
        self.assertEqual(run.judge('debug', [{'id': apply_row, 'status': core.FAIL}], [], None, {apply_row})[0], core.FAIL)

    def test_apply_job_is_queued_as_the_given_account_with_three_ids(self):
        import job_rows_fixtures as fx
        sql = fx._enqueue_any('calendar', 'calendar-day-plan-apply', {'plan-id': 'p', 'operation-id': 'o', 'briefing-run-id': 'b'}, 'aaaaaaaa-0000-0000-0000-000000000000')
        self.assertIn("'aaaaaaaa-0000-0000-0000-000000000000'::uuid", sql)
        self.assertIn('.calendar-day-plan-apply', sql)
        own = fx._enqueue_any('calendar', 'calendar-day-plan-apply', {}, None)
        self.assertIn('SELECT gen_random_uuid(), actor_user_id,', own)

    def test_stand_in_read_back_returns_the_next_events_line(self):
        import standins_host as host
        p = host.Proc(['python3', '-c', "import sys\nfor l in sys.stdin:\n print('noise'); print('events [{\"id\": \"jap1\"}]', flush=True)"])
        try:
            self.assertEqual(p.ask('dump-events', 'events '), '[{"id": "jap1"}]')
        finally:
            p.stop()

    def test_generated_secrets_are_unique_per_run(self):
        import standins_host as host
        a, b = host.make_secrets(), host.make_secrets()
        self.assertTrue(all(a[k] != b[k] for k in a))




class UpgradeRows(unittest.TestCase):
    BOTH = ('job:host:system.upgrade-check', 'job:host:system.upgrade-notify')

    def rows(self, status):
        return [{'id': i, 'status': status} for i in self.BOTH]

    def test_a_clean_run_passes_when_both_rows_pass(self):
        import phase8_upgrade_linux as run
        self.assertEqual(run.judge(self.rows(core.PASS), None)[0], core.PASS)

    def test_negative_control_a_failed_row_fails_the_run(self):
        import phase8_upgrade_linux as run
        mixed = [{'id': self.BOTH[0], 'status': core.PASS}, {'id': self.BOTH[1], 'status': core.FAIL}]
        self.assertEqual(run.judge(mixed, None)[0], core.FAIL)

    def test_negative_control_each_control_must_fail_both_rows(self):
        import phase8_upgrade_linux as run
        import job_rows_upgrade as up
        reasons = {'stop-release-feed': 'the scheduled check never finished',
                   'older-release': 'run completed but its result is missing', 'feed-error': 'run completed but its result is missing'}
        self.assertEqual(set(reasons), set(up.CONTROLS))
        for name in up.CONTROLS:
            failed = [{'id': r['id'], 'status': core.FAIL, 'reason': reasons[name]} for r in self.rows(core.FAIL)]
            self.assertEqual(run.judge(failed, name)[0], core.FAIL)
            self.assertEqual(run.judge(self.rows(core.PASS), name)[0], core.INCOMPLETE)

    def test_negative_control_a_feed_error_that_fails_the_run_is_not_a_quiet_skip(self):
        import phase8_upgrade_linux as run
        retried = [{'id': r['id'], 'status': core.FAIL, 'reason': 'the scheduled check never finished'} for r in self.rows(core.FAIL)]
        self.assertEqual(run.judge(retried, 'feed-error')[0], core.INCOMPLETE)

    def test_the_rows_read_what_the_scenario_saw(self):
        import job_rows_upgrade as up
        done = {'id': 'r', 'state': 'completed'}
        seen = {'version': '8.0.0', 'record': '8.0.0', 'check': done, 'notify': done,
                'notices_first': 1, 'notices_second': 1, 'notify_again': 0, 'notes': 'Notes for 8.0.0'}
        self.assertEqual(up.job_upgrade_check(None, {'upgrade': dict(seen)})[0], core.PASS)
        self.assertEqual(up.job_upgrade_notify(None, {'upgrade': dict(seen)})[0], core.PASS)

    def test_negative_control_no_record_or_a_second_notice_fails_the_rows(self):
        import job_rows_upgrade as up
        done = {'id': 'r', 'state': 'completed'}
        base = {'version': '8.0.0', 'record': '8.0.0', 'check': done, 'notify': done,
                'notices_first': 1, 'notices_second': 1, 'notify_again': 0, 'notes': 'Notes for 8.0.0'}
        self.assertEqual(up.job_upgrade_check(None, {'upgrade': {**base, 'record': None}})[0], core.FAIL)
        self.assertEqual(up.job_upgrade_check(None, {'upgrade': {**base, 'notes': ''}})[0], core.FAIL)
        self.assertEqual(up.job_upgrade_notify(None, {'upgrade': {**base, 'notices_second': 2}})[0], core.FAIL)
        self.assertEqual(up.job_upgrade_notify(None, {'upgrade': {**base, 'notify': None}})[0], core.FAIL)


class ProactiveRows(unittest.TestCase):
    ROW = 'job:host:proactive-scan-source'
    DONE = {'id': 'r', 'state': 'completed'}
    SEEN = {'run': DONE, 'runs': 1, 'schedules': 1, 'signals': 1, 'scheduled_cards': 1, 'refresh_status': 200, 'refresh_cards': 1}

    def test_a_scan_that_places_one_card_and_a_refresh_that_places_another_passes(self):
        import job_rows_proactive as pro
        self.assertEqual(pro.judge_source(dict(self.SEEN))[0], core.PASS)

    def test_negative_control_each_missing_result_fails_the_row(self):
        import job_rows_proactive as pro
        for change in ({'scheduled_cards': 0}, {'signals': 0}, {'refresh_cards': 0}, {'runs': 2}, {'schedules': 2}, {'run': None},
                       {'run': {'id': 'r', 'state': 'failed'}}):
            got = pro.judge_source({**self.SEEN, **change})[0]
            self.assertEqual(got, core.FAIL, change)

    def test_there_is_one_row_per_source_and_the_queue_row_needs_all_of_them(self):
        import job_rows_proactive as pro
        self.assertEqual(set(pro.SOURCES), {'tasks', 'calendar', 'notes', 'email'})
        for rid in pro.ROWS:
            self.assertIn(rid, core.JOB_ROWS)
        seen = {s: dict(self.SEEN) for s in pro.SOURCES}
        self.assertEqual(pro.job_proactive_scan(None, {'proactive': seen, 'mail': {'username': 'u', 'password': 'p'}})[0], core.PASS)
        for s in pro.SOURCES:
            bad = {**seen, s: {**self.SEEN, 'scheduled_cards': 0}}
            self.assertEqual(pro.job_proactive_scan(None, {'proactive': bad, 'mail': {'username': 'u', 'password': 'p'}})[0], core.FAIL, s)
            self.assertEqual(core.JOB_ROWS[pro.SOURCE_ROWS[s]](None, {'proactive': bad})[0], core.FAIL, s)

    def test_notes_and_email_rows_pass_on_a_clean_scan_without_a_card(self):
        import job_rows_proactive as pro
        seen = {'source': 'notes', 'run': {'state': 'completed'}, 'runs': 1, 'schedules': 1, 'signals': 1, 'scheduled_cards': 0,
                'state_ok': 1, 'refresh_status': 202, 'refresh_cards': 0}
        self.assertEqual(pro.judge_source(seen)[0], core.PASS)
        for change in ({'state_ok': 0}, {'signals': 0}, {'scheduled_cards': 1}, {'runs': 0}, {'schedules': 0}, {'refresh_status': 500}):
            self.assertEqual(pro.judge_source({**seen, **change})[0], core.FAIL, change)

    def test_signals_are_counted_from_the_scan_log_lines_for_one_source(self):
        import job_rows_proactive as pro
        lines = ['{"msg":"proactive scan","source":"notes","signalsReceived":2}',
                 '{"msg":"proactive scan","source":"email","signalsReceived":1}', 'not json',
                 '{"msg":"other","source":"notes","signalsReceived":9}',
                 '{"msg":"proactive scan","source":"notes","signalsReceived":0}']
        self.assertEqual(pro.signals_logged(lines, 'notes'), 2)
        self.assertEqual(pro.signals_logged(lines, 'tasks'), 0)
        self.assertIn('nothing-planted', pro.CONTROLS)

    def test_negative_control_the_run_verdicts(self):
        import job_rows_proactive as pro
        import phase8_proactive_linux as run
        every = lambda s: [{'id': r, 'status': s} for r in pro.ROWS]  # noqa: E731
        self.assertEqual(run.judge(every(core.PASS), None)[0], core.PASS)
        held = [{'id': r, 'status': core.FAIL if r in (pro.ROW, pro.SOURCE_ROWS['tasks'], pro.SOURCE_ROWS['calendar']) else core.PASS}
                for r in pro.ROWS]
        self.assertEqual(run.judge(held, 'quiet-hours')[0], core.FAIL)
        self.assertEqual(run.judge(every(core.FAIL), 'quiet-hours')[0], core.INCOMPLETE)
        self.assertEqual(run.judge(every(core.FAIL), 'source-off')[0], core.FAIL)
        self.assertEqual(run.judge(every(core.PASS), 'source-off')[0], core.INCOMPLETE)
        self.assertEqual(run.judge(every(core.FAIL), 'nothing-planted')[0], core.FAIL)
        self.assertEqual(run.judge(every(core.PASS), 'nothing-planted')[0], core.INCOMPLETE)
        self.assertEqual(run.judge(every(core.PASS), 'quiet-hours')[0], core.INCOMPLETE)
        self.assertEqual(run.judge(every(core.FAIL), None, True)[0], core.FAIL)
        self.assertEqual(run.judge(every(core.PASS), None, True)[0], core.INCOMPLETE)
        self.assertEqual(run.judge(every(core.PASS)[:1], None)[0], core.INCOMPLETE)



class SameLocalDayTest(unittest.TestCase):
    def test_the_planted_event_stays_before_local_midnight(self):
        from datetime import datetime, timedelta, timezone
        import job_rows_proactive as j
        late = datetime(2026, 12, 8, 7, 20, tzinfo=timezone.utc)  # 23:20 in Los Angeles
        self.assertEqual(j._same_local_day(late, timedelta(minutes=45)), datetime(2026, 12, 8, 7, 59, 30, tzinfo=timezone.utc))
        noon = datetime(2026, 12, 8, 12, 0, tzinfo=timezone.utc)
        self.assertEqual(j._same_local_day(noon, timedelta(minutes=45)), noon + timedelta(minutes=45))

class CheckinsJudge(unittest.TestCase):
    def test_each_control_must_fail_exactly_its_row(self):
        import phase8_checkins_linux as m
        ok = {r: core.PASS for r in m.ROWS}
        self.assertEqual(m.judge(ok, None)[0], core.PASS)
        for control, row in m.CONTROLS.items():
            failed = dict(ok, **{row: core.FAIL})
            self.assertEqual(m.judge(failed, control)[0], core.FAIL)
            self.assertEqual(m.judge(ok, control)[0], core.INCOMPLETE)


if __name__ == '__main__':
    unittest.main()


import chat_row  # noqa: E402


class ChatRowTests(unittest.TestCase):
    """The chat row's judgement, with the receipts and the task list faked. The real turn runs only on the VMs."""

    def judge(self, receipts, tasks, thread, why='', skip=0):
        class C:
            def call(self, method, path, body=None, timeout=60):
                return 200, {'tasks': tasks}
        real = chat_row.receipts
        chat_row.receipts = lambda url, timeout=10: receipts
        try:
            return chat_row.judge(C(), 'http://x', 'm-1', 'marker-1', thread, why, skip)
        finally:
            chat_row.receipts = real

    GOOD = [{'path': '/v1/chat/completions', 'model': 'm-1', 'tools': ['tasks_create'], 'tool_call': 'tasks_create'}]
    THREAD = {'messages': [{'role': 'assistant', 'text': 'fixture reply'}]}

    def test_passes_on_receipt_task_and_answer(self):
        self.assertEqual(self.judge(self.GOOD, [{'title': 'marker-1'}], self.THREAD), (True, ''))

    def test_fails_when_the_model_never_saw_the_saved_model(self):
        other = [dict(self.GOOD[0], model='sample')]
        self.assertFalse(self.judge(other, [{'title': 'marker-1'}], self.THREAD)[0])

    def test_receipts_from_earlier_turns_do_not_count(self):
        self.assertFalse(self.judge(self.GOOD, [{'title': 'marker-1'}], self.THREAD, skip=1)[0])

    def test_fails_when_the_task_row_is_missing(self):
        self.assertFalse(self.judge(self.GOOD, [], self.THREAD)[0])

    def test_fails_when_the_thread_has_no_answer(self):
        self.assertFalse(self.judge(self.GOOD, [{'title': 'marker-1'}], {'messages': []})[0])

    def test_fails_when_the_turn_never_ran(self):
        self.assertEqual(self.judge(self.GOOD, [{'title': 'marker-1'}], None, 'timeout'), (False, 'timeout'))

    def test_row_follows_the_turn(self):
        row = core.Row('chat-tools', 'chat', 'x')
        core.run_chat(None, row, lambda c: (True, ''))
        self.assertEqual(row.status, core.PASS)
        core.run_chat(None, row, lambda c: (False, 'no'))
        self.assertEqual(row.status, core.FAIL)


class F5RowTests(unittest.TestCase):
    """Judges and registration for the five rows added by JS-546 F5. Each judge has a pass case and one failing control."""

    def setUp(self):
        import job_rows_f5 as f5
        import job_rows_proactive as pro
        import job_rows_standins as si
        self.f5, self.pro, self.si = f5, pro, si
        self.day = '2026-12-09'
        self.mine = f5.MARKER + '\n**user:** hello there\n**assistant:** hi back\n'

    def test_archive_passes_with_both_turns_and_the_person_file_untouched(self):
        self.assertEqual(self.f5.judge_archive(self.day, self.mine, 'mine', 'mine', 'hello there', 'hi back')[0], core.PASS)

    def test_archive_fails_with_no_file(self):
        self.assertEqual(self.f5.judge_archive(self.day, None, 'p', 'p', 'hello there', 'hi back')[0], core.FAIL)

    def test_archive_fails_without_the_marker(self):
        self.assertEqual(self.f5.judge_archive(self.day, '**user:** hello there\n**assistant:** hi back', 'p', 'p', 'hello there', 'hi back')[0], core.FAIL)

    def test_archive_fails_when_a_turn_is_missing(self):
        text = self.f5.MARKER + '\n**user:** hello there\n'
        self.assertEqual(self.f5.judge_archive(self.day, text, 'p', 'p', 'hello there', 'hi back')[0], core.FAIL)

    def test_archive_fails_when_the_person_file_changed(self):
        self.assertEqual(self.f5.judge_archive(self.day, self.mine, 'overwritten', 'p', 'hello there', 'hi back')[0], core.FAIL)

    def test_reminder_notice_passes_on_the_exact_notice(self):
        found = {'title': 'Reminder from Moss', 'body': 'water the plants', 'href': '/chat/messages/m1'}
        self.assertEqual(self.f5.judge_reminder_notice(found, 'm1', 'water the plants')[0], core.PASS)

    def test_reminder_notice_fails_when_nothing_was_saved(self):
        self.assertEqual(self.f5.judge_reminder_notice(None, 'm1', 'x')[0], core.FAIL)

    def test_reminder_notice_fails_on_a_wrong_link(self):
        found = {'title': 'Reminder from Moss', 'body': 'x', 'href': '/chat/messages/other'}
        self.assertEqual(self.f5.judge_reminder_notice(found, 'm1', 'x')[0], core.FAIL)

    def test_dispatch_passes_when_the_account_succeeded_and_a_run_was_queued(self):
        state = {'accounts': [{'accountId': 'a1', 'status': 'succeeded'}]}
        self.assertEqual(self.f5.judge_dispatch(state, 'a1', ['r1'], ['r1', 'r2'])[0], core.PASS)

    def test_dispatch_fails_when_no_run_was_queued(self):
        state = {'accounts': [{'accountId': 'a1', 'status': 'succeeded'}]}
        self.assertEqual(self.f5.judge_dispatch(state, 'a1', ['r1'], ['r1'])[0], core.FAIL)

    def test_dispatch_fails_when_the_account_row_failed_or_is_absent(self):
        bad = {'accounts': [{'accountId': 'a1', 'status': 'failed'}]}
        self.assertEqual(self.f5.judge_dispatch(bad, 'a1', [], ['r2'])[0], core.FAIL)
        self.assertEqual(self.f5.judge_dispatch({'accounts': []}, 'a1', [], ['r2'])[0], core.FAIL)

    def test_digest_passes_when_the_watermark_passed_the_notice(self):
        self.assertEqual(self.si.judge_digest({'lastDigestSentAt': '2026-12-10T10:00:01.000Z'}, '2026-12-10T10:00:00.000Z')[0], core.PASS)

    def test_digest_fails_when_the_watermark_never_moved(self):
        self.assertEqual(self.si.judge_digest({}, '2026-12-10T10:00:00.000Z')[0], core.FAIL)
        self.assertEqual(self.si.judge_digest(None, '2026-12-10T10:00:00.000Z')[0], core.FAIL)

    def test_digest_fails_when_the_watermark_is_older_than_the_notice(self):
        self.assertEqual(self.si.judge_digest({'lastDigestSentAt': '2026-12-09T00:00:00.000Z'}, '2026-12-10T10:00:00.000Z')[0], core.FAIL)

    def own_rows(self):
        """Every row this class covers, read from the modules that define them, so import order never matters."""
        return {**self.f5.ROWS, self.pro.ROW: self.pro.job_proactive_scan, **self.si.STANDIN_ROWS}

    def test_new_rows_are_registered_and_on_the_checklist(self):
        ids = {r.id for r in core.build_checklist()}
        for rid in ('job:host:chat.archive-day', 'job:host:chat.notify-reminder', 'job:host:connectors.email-refresh-dispatch',
                    'job:host:notifications.digest.compose', 'job:host:proactive-scan-source'):
            self.assertIn(rid, ids)
            self.assertIn(rid, self.own_rows())

    def test_digest_is_a_mail_row_so_the_mail_controls_must_fail_it(self):
        self.assertIn('job:host:notifications.digest.compose', self.si.MAIL_ROWS)

    def test_every_new_control_names_a_registered_row(self):
        for control, row in self.f5.CONTROL_ROWS.items():
            self.assertIn(row, self.own_rows(), control)

    def test_the_proactive_queue_row_is_incomplete_without_the_mail_stand_in(self):
        self.assertEqual(self.pro.job_proactive_scan(None, {'mail': None})[0], core.INCOMPLETE)

    def test_dispatch_control_fails_when_the_sweep_schedule_is_disabled(self):
        sql = FakeSql({'SELECT count(*)': ['0'], 'UPDATE moss_queue.schedules SET disabled_reason': ['1']})
        def call(self, m, p, b=None, timeout=60):
            if p.endswith('/accounts'):
                return 200, {'accounts': [{'id': 'a1', 'providerId': core.MAIL_PROVIDER, 'status': 'active'}]}
            return (202, {'refreshId': 'f1'}) if m == 'POST' else (200, {'kinds': [], 'runs': []})
        client = type('C', (), {'call': call})()
        ctx = {'sql': sql, 'mail': {'username': 'u', 'password': 'p'}, 'negative': 'no-dispatch'}
        self.f5.SCHEDULE_WAIT = 1
        status, why = self.f5.job_email_refresh_dispatch(client, ctx)
        self.assertEqual(status, core.FAIL)
        self.assertIn('sweep never ran', why)
        self.assertTrue(any("disabled_reason = NULL" in x for x in sql.seen), 'the schedule must be restored')

    def test_dispatch_control_is_incomplete_when_no_schedule_could_be_paused(self):
        sql = FakeSql({})
        def call(self, m, p, b=None, timeout=60):
            if p.endswith('/accounts'):
                return 200, {'accounts': [{'id': 'a1', 'providerId': core.MAIL_PROVIDER, 'status': 'active'}]}
            return (202, {'refreshId': 'f1'}) if m == 'POST' else (200, {'kinds': [], 'runs': []})
        client = type('C', (), {'call': call})()
        ctx = {'sql': sql, 'mail': {'username': 'u', 'password': 'p'}, 'negative': 'no-dispatch'}
        self.assertEqual(self.f5.job_email_refresh_dispatch(client, ctx)[0], core.INCOMPLETE)
