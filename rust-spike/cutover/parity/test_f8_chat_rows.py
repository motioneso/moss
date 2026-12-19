"""Checker sensitivity for the three chat job rows fixed in F8. No database or VM access."""
import unittest
from unittest import mock

import job_rows_fixtures as fx
import job_rows_model as model
import job_rows_push as push

OWNER = '11111111-1111-1111-1111-111111111111'


class FakeSql:
    """Records every statement and answers from `answers`, a list of (needle, reply) tried in order."""

    def __init__(self, answers=()):
        self.log, self.answers = [], list(answers)

    def __call__(self, query, *rest):
        self.log.append(query)
        for needle, reply in self.answers:
            if needle in query:
                return reply(query) if callable(reply) else reply
        return []

    def index(self, needle):
        return next(i for i, q in enumerate(self.log) if needle in q)


class HeartbeatRow(unittest.TestCase):
    def test_sweep_schedule_dropped_and_queue_drained_before_counting(self):
        busy = iter(['2', '1', '0'])
        sql = FakeSql([('state IN', lambda q: [next(busy)]), ('app.chat_messages', ['1']), ('chat.heartbeat-notify', ['3'])])
        ctx = {'sql': sql, 'owner': OWNER}
        sleeps = []
        with mock.patch.object(fx, '_owner_id', return_value=OWNER):
            base = fx.quiet_heartbeat(ctx, sleep=sleeps.append)
        self.assertEqual(base, (1, 3))
        self.assertEqual(len(sleeps), 2)
        self.assertLess(sql.index("DELETE FROM moss_queue.schedules WHERE queue = 'chat.heartbeat-sweep'"), sql.index('state IN'))

    def test_gives_up_loudly_when_the_queue_never_drains(self):
        sql = FakeSql([('state IN', ['1'])])
        ticks = iter(range(0, 1000, 50))
        with mock.patch.object(fx, '_owner_id', return_value=OWNER):
            with self.assertRaises(RuntimeError):
                fx.quiet_heartbeat({'sql': sql}, sleep=lambda s: None, now=lambda: next(ticks))

    def test_counts_are_measured_against_what_was_already_there(self):
        # An earlier scheduled check-in left one message and one notification job.
        self.assertTrue(fx.heartbeat_counts_ok(2, '1', '0', 2, 0, (1, 1)))
        # The old absolute check wanted 1 and 1 and failed whenever anything was already there.
        self.assertFalse(fx.heartbeat_counts_ok(2, '1', '0', 2, 0, (0, 0)))
        self.assertFalse(fx.heartbeat_counts_ok(1, '1', '0', 2, 0, (1, 1)))
        self.assertFalse(fx.heartbeat_counts_ok(2, '1', '1', 2, 0, (1, 1)))
        self.assertFalse(fx.heartbeat_counts_ok(2, '1', '0', 2, 1, (1, 1)))


class ReminderRow(unittest.TestCase):
    def test_waits_until_due_and_gives_up(self):
        answers = iter([['0'], ['0'], ['1']])
        sleeps = []
        self.assertTrue(push.wait_until_due({'sql': lambda q: next(answers)}, 'r', sleep=sleeps.append))
        self.assertEqual(len(sleeps), 2)
        clock = iter(range(0, 1000, 10))
        self.assertFalse(push.wait_until_due({'sql': lambda q: ['0']}, 'r', sleep=lambda s: None, now=lambda: next(clock), patience=30))

    def test_job_is_queued_only_after_the_reminder_is_due(self):
        due = {'now': False}
        seen = {}

        def sql(query, *rest):
            if 'due_at <= now()' in query:
                return ['1'] if due['now'] else ['0']
            if 'SELECT version' in query:
                return ['1']
            return []

        def start(ctx, kind, params):
            seen['due_when_queued'] = due['now']
            seen['delay'] = [q for q in log if 'INSERT INTO app.chat_reminders' in q]

        log = []

        def recording_sql(query, *rest):
            log.append(query)
            return sql(query, *rest)

        def sleep(_):
            due['now'] = True

        ctx = {'sql': recording_sql, 'push': {'plant': lambda *a: None, 'receipts': lambda: []}}
        with mock.patch.object(push, '_owner_id', return_value=OWNER), mock.patch.object(push, '_start_host_job', start), \
                mock.patch.object(push, '_finished', return_value=None), mock.patch.object(push.core, 'job_runs', return_value=[]), mock.patch.object(push.time, 'sleep', sleep), \
                mock.patch.object(push.time, 'monotonic', side_effect=iter(range(0, 10000))):
            push.run_push(None, ctx, 'chat.deliver-reminder')
        self.assertTrue(seen['due_when_queued'])
        self.assertIn("'stretch',1,", seen["delay"][0])


class VoiceRow(unittest.TestCase):
    def test_main_is_the_drawers_newest_chat_before_the_request_is_queued(self):
        thread = '22222222-2222-2222-2222-222222222222'
        sql = FakeSql([('is_main AND NOT incognito', [thread]), ('SELECT count(*)', ['1'])])
        ctx = {'sql': sql, 'fx': {'modelPort': 1}}
        with mock.patch.object(model, 'setup', return_value=True), mock.patch.object(model, 'install_voice_agent'), \
                mock.patch.object(model, 'call'), mock.patch.object(model, 'started', return_value=set()), \
                mock.patch.object(model, '_start_host_job'), mock.patch.object(model, '_finished', return_value={'state': 'completed'}), \
                mock.patch.object(model, '_owner_id', return_value=OWNER):
            model.job_voice_request(None, ctx)
        newest = sql.index('UPDATE app.chat_threads SET last_active_at')
        self.assertIn(thread, sql.log[newest])
        self.assertLess(newest, sql.index('INSERT INTO app.chat_voice_requests'))



class ShowMainSwitch(unittest.TestCase):
    def test_skip_switch_leaves_the_drawer_alone(self):
        import job_rows_model as m
        seen = []
        ctx = {'sql': lambda q: seen.append(q) or []}
        with mock.patch.dict('os.environ', {'MOSS_PARITY_SKIP_SHOW_MAIN': '1'}):
            m.show_main(ctx, 'o', 't')
        self.assertEqual(seen, [])
        with mock.patch.dict('os.environ', {}, clear=False):
            os_env = __import__('os').environ
            os_env.pop('MOSS_PARITY_SKIP_SHOW_MAIN', None)
            m.show_main(ctx, 'o', 't')
        self.assertEqual(len(seen), 1)


class VoiceBreak(unittest.TestCase):
    def test_break_adds_a_newer_drawer_chat_only_when_asked(self):
        import job_rows_model as m
        seen = []
        ctx = {'sql': lambda q: seen.append(q) or []}
        with mock.patch.dict('os.environ', {}, clear=False):
            __import__('os').environ.pop('MOSS_PARITY_VOICE_BREAK', None)
            self.assertFalse(m.break_voice_path(ctx, 'o'))
        self.assertEqual(seen, [])
        with mock.patch.dict('os.environ', {'MOSS_PARITY_VOICE_BREAK': '1'}):
            self.assertTrue(m.break_voice_path(ctx, 'o'))
        self.assertEqual(len(seen), 1)
        self.assertIn("'drawer',false,", seen[0])
        self.assertIn("max(last_active_at) + interval '1 second'", seen[0])

    def test_control_requires_a_completed_job_and_its_request_specific_defer(self):
        import job_rows_model as m
        from contextlib import ExitStack
        with ExitStack() as stack:
            for name in ('install_voice_agent', 'call', 'started', '_start_host_job', 'show_main'):
                stack.enter_context(mock.patch.object(m, name))
            for name, value in [('break_voice_path', True), ('setup', True), ('_owner_id', 'o')]:
                stack.enter_context(mock.patch.object(m, name, return_value=value))
            finished = stack.enter_context(mock.patch.object(m, '_finished'))
            for state, deferred, expected in [('completed', '1', m.core.FAIL), ('completed', '0', m.core.INCOMPLETE),
                                               ('failed', '1', m.core.INCOMPLETE)]:
                finished.return_value = {'state': state}
                calls = []
                def sql(query):
                    calls.append(query)
                    return [deferred] if "j.payload->'params'" in query else []
                self.assertEqual(m.job_voice_request(None, {'sql': sql})[0], expected)
                if state == 'completed':
                    self.assertIn("->>'resourceId'=v.id::text", calls[-1])
                    self.assertIn("->>'waited'='1'", calls[-1])

    def test_the_row_breaks_the_path_after_main_is_shown(self):
        import job_rows_model as m
        order = []
        with mock.patch.object(m, 'show_main', lambda *a: order.append('show')), \
                mock.patch.object(m, 'break_voice_path', lambda *a: order.append('break')), \
                mock.patch.object(m, 'setup', return_value=True), mock.patch.object(m, 'install_voice_agent'), \
                mock.patch.object(m, 'call'), mock.patch.object(m, 'started', return_value=set()), \
                mock.patch.object(m, '_start_host_job'), mock.patch.object(m, '_finished', return_value=None), \
                mock.patch.object(m, '_owner_id', return_value='o'):
            m.job_voice_request(None, {'sql': lambda q: [], 'negative': None, 'fx': {}})
        self.assertEqual(order, ['show', 'break'])


if __name__ == '__main__':
    unittest.main()
