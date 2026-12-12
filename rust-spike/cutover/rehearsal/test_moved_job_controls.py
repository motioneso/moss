"""Host checks: setup errors, missing receipts and ineffective controls fail closed."""
import unittest

from moved_job_controls import effect_pair, first_unproven


class MovedJobControlsTest(unittest.TestCase):
    def sql(self, exists=True, removal=True):
        state = {'exists': exists, 'removed': False}

        def execute(query):
            if query == 'remove':
                state['removed'] = True
                if removal:
                    state['exists'] = False
                return []
            return ['1'] if state['exists'] else ['0']
        return execute, state

    def test_completed_effect_and_removed_effect_use_identical_judge(self):
        sql, state = self.sql()
        result = effect_pair(sql, {'state': 'completed'}, 'read', ['1'], 'remove')
        self.assertTrue(result['proven'])
        self.assertTrue(state['removed'])
        self.assertEqual(result['wrongResult'], 'fail')

    def test_failed_job_or_missing_baseline_cannot_count_as_control(self):
        for exists, job_state in ((True, 'failed'), (False, 'completed')):
            sql, state = self.sql(exists)
            result = effect_pair(sql, {'state': job_state}, 'read', ['1'], 'remove')
            self.assertFalse(result['proven'])
            self.assertFalse(state['removed'])
            self.assertEqual(result['wrongResult'], 'not-run')

    def test_outbound_job_needs_its_receipt_before_mutation(self):
        sql, state = self.sql()
        self.assertFalse(effect_pair(sql, {'state': 'completed'}, 'read', ['1'], 'remove', outbound=True)['proven'])
        self.assertFalse(state['removed'])
        self.assertTrue(effect_pair(sql, {'state': 'completed'}, 'read', ['1'], 'remove',
                                    receipts=[{'path': '/v1/embeddings'}], outbound=True)['proven'])

    def test_ineffective_mutation_is_not_a_detected_control(self):
        sql, _ = self.sql(removal=False)
        self.assertFalse(effect_pair(sql, {'state': 'completed'}, 'read', ['1'], 'remove')['proven'])

    def test_sql_setup_error_is_not_control_evidence(self):
        def refused(_):
            raise RuntimeError('setup refused')
        with self.assertRaises(RuntimeError):
            effect_pair(refused, {'state': 'completed'}, 'read', ['1'], 'remove')

    def test_assignment_ignores_aliases_and_prior_passes(self):
        rows = [{'runtimeKinds': ['one']}, {'runtimeKinds': ['two']},
                {'runtimeKinds': ['two', 'three']}, {'runtimeKinds': ['four']}]
        self.assertEqual(first_unproven(rows, {'one'}, 2), ['two', 'three'])


if __name__ == '__main__':
    unittest.main()
