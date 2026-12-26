"""F25 adapter orchestration with fake I/O; no worker execution is claimed."""
from contextlib import ExitStack
import itertools
import unittest
from unittest.mock import patch

import moved_local_jobs as local
import moved_model_jobs as model


THREAD = '11111111-1111-4111-8111-111111111111'
USER = '22222222-2222-4222-8222-222222222222'
REPLY = '33333333-3333-4333-8333-333333333333'
REMINDER = '44444444-4444-4444-8444-444444444444'
TOKEN = '55555555-5555-4555-8555-555555555555'


class AdapterOrchestrationTest(unittest.TestCase):
    def check_adapter(self, adapter, variant='good'):
        """Keep the real adapter and effect judge; replace only boundary I/O."""
        peer = [] if variant == 'no-receipt' else [
            {'path': '/v1/chat/completions'}, {'path': '/v1/embeddings'}]
        reads, writes, starts = [], [], []
        removed = False
        completed = None if variant == 'no-run' else {
            'id': 'current-run', 'state': 'failed' if variant == 'failed' else 'completed'}
        expected_path = '/v1/embeddings' if adapter == 'embed' else '/v1/chat/completions'
        queue = {
            'embed': 'chat.embed-turn', 'summary': 'chat.summarize-conversation',
            'facts': 'chat.extract-facts', 'read': 'chat.scheduled-read',
            'bookkeeping': 'chat.scheduled-read-bookkeeping',
            'monitor': 'connectors:email-monitor',
        }[adapter]

        def sql(query):
            nonlocal removed
            if query.startswith('SELECT'):
                reads.append(query)
                if adapter == 'embed':
                    self.assertIn("source_kind='chat'", query)
                    self.assertIn("source_path='" + THREAD + "'", query)
                    saved = '1/proof-embedding'
                elif adapter == 'summary':
                    self.assertIn("WHERE id='" + THREAD + "'", query)
                    self.assertIn('summary_revision', query)
                    self.assertIn('summary_covered_through_message_id', query)
                    saved = 'fixture summary/1/' + REPLY
                elif adapter == 'facts':
                    self.assertIn('JOIN app.memory_fact_sources', query)
                    self.assertIn("e.source_ref='" + THREAD + "'", query)
                    self.assertIn("predicate || '/' || object_text || '/' || status", query)
                    saved = 'prefers/oat milk in coffee/active'
                elif adapter in ('read', 'bookkeeping'):
                    self.assertIn("r.reminder_id='" + REMINDER + "'", query)
                    self.assertIn("m.id='" + REPLY + "'", query)
                    self.assertIn("m.body LIKE '%Moved scheduled task " + TOKEN + "%'", query)
                    self.assertIn("r.attempt_state='terminal'", query)
                    saved = '1'
                else:
                    self.assertIn("owner_user_id='owner'", query)
                    self.assertIn("key='connector." + TOKEN + ".monitor_status'", query)
                    self.assertIn("value_json->>'lastRunAt' IS NOT NULL", query)
                    self.assertIn("value_json->>'status' IN ('ok','degraded','gap')", query)
                    saved = '1'
                return ['wrong' if removed or variant == 'missing' else saved]
            writes.append(query)
            if query.startswith('DELETE') or "wrong synthetic result" in query or 'conversation_summary=NULL' in query:
                removed = True
            return []

        def finished(*args):
            if adapter == 'monitor' and variant == 'no-run':
                raise AssertionError('no finished run within deadline')
            if variant not in ('stale-receipt', 'no-receipt'):
                peer.append({'path': '/health' if variant == 'wrong-receipt' else expected_path})
            return completed

        def start(ctx, requested_queue, params):
            starts.append((requested_queue, params))

        ticks = itertools.count(0, 200)
        ctx = {'sql': sql, 'fx': {}}
        with ExitStack() as stack:
            for name, replacement in {
                '_plant_model_route': lambda *args: None,
                '_set_embedding_endpoint': lambda *args: None,
                '_plant_chat': lambda *args: (THREAD, [USER, REPLY]),
                '_owner_id': lambda *args: 'owner',
                'core_uuid': lambda: TOKEN,
                '_plant_read': lambda *args: (REMINDER, REPLY, ''),
                '_start_host_job': start,
                '_finished': finished,
            }.items():
                stack.enter_context(patch.object(model.fixtures, name, replacement))
            stack.enter_context(patch.object(model.fixtures, '_read_job',
                                            side_effect=lambda ctx, *args: starts.append(args)))
            stack.enter_context(patch.object(model.core, 'job_runs', return_value=[{'id': 'old-run'}]))
            waiter = stack.enter_context(patch.object(model.core, 'wait_job', side_effect=finished))
            enqueue = stack.enter_context(patch.object(local.model, 'enqueue'))
            stack.enter_context(patch.object(model.time, 'monotonic', side_effect=lambda: next(ticks)))
            stack.enter_context(patch.object(model.time, 'sleep', side_effect=AssertionError('unexpected wait')))
            if adapter in ('embed', 'summary'):
                result = model.chat_pair(None, ctx, 'host:' + queue, lambda: list(peer))
                self.assertEqual(starts[0][0], queue)
                self.assertEqual(starts[0][1]['threadId'], THREAD)
                if adapter == 'summary':
                    self.assertEqual(starts[0][1]['throughMessageId'], REPLY)
                    self.assertEqual(starts[0][1]['expectedRevision'], 0)
            elif adapter == 'facts':
                result = model.facts_pair(None, ctx, lambda: list(peer))
                self.assertEqual(starts, [(queue, {
                    'threadId': THREAD, 'userMessageId': USER, 'assistantMessageId': REPLY})])
            elif adapter in ('read', 'bookkeeping'):
                result = model.scheduled_pair(None, ctx, 'host:' + queue, lambda: list(peer))
                if adapter == 'bookkeeping':
                    self.assertEqual(starts, [(queue, REMINDER, REPLY, TOKEN, 1)])
                    self.assertIn("attempt_lease_until=now()-interval '5 seconds'", writes[0])
                    self.assertIn("attempt_message_id='" + REPLY + "'", writes[0])
                else:
                    self.assertEqual(starts, [(queue, REMINDER)])
            else:
                if variant == 'no-run':
                    with self.assertRaisesRegex(AssertionError, 'no finished run within deadline'):
                        local.email_monitor_pair(None, ctx)
                    self.assertFalse(removed)
                    self.assertEqual(reads, [])
                    return
                result = local.email_monitor_pair(None, ctx)
                enqueue.assert_called_once_with(ctx, 'connectors', 'email-monitor', {'account-id': TOKEN})
                waiter.assert_called_once_with(None, queue, {'old-run'})

        should_pass = variant == 'good'
        self.assertEqual(result['proven'], should_pass)
        if should_pass:
            evidence = result['evidence'][0]
            self.assertTrue(evidence['controlDetected'])
            self.assertEqual(evidence['wrongResult'], 'fail')
            self.assertEqual(reads[-2], reads[-1])
            self.assertTrue(removed)
            self.assertEqual(evidence['receiptCount'], 0 if adapter == 'monitor' else 1)
        else:
            self.assertFalse(removed, 'invalid baseline must never run a result-removal control')
        return result

    def exercise(self, adapter):
        variants = ['good', 'failed', 'no-run', 'missing']
        if adapter != 'monitor':
            variants += ['stale-receipt', 'no-receipt', 'wrong-receipt']
        for variant in variants:
            with self.subTest(variant=variant):
                self.check_adapter(adapter, variant)

    def test_embedding_adapter(self):
        self.exercise('embed')

    def test_summary_adapter(self):
        self.exercise('summary')

    def test_facts_adapter(self):
        self.exercise('facts')

    def test_scheduled_read_adapter(self):
        self.exercise('read')

    def test_bookkeeping_adapter(self):
        self.exercise('bookkeeping')

    def test_email_monitor_adapter(self):
        self.exercise('monitor')


if __name__ == '__main__':
    unittest.main()
