import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'parity'))
import parity_core as core
from moved_model_controls import model_check


class ModelControls(unittest.TestCase):
    def run_row(self, *, negative=False, baseline=True, worker='completed', fresh=True, path='/v1/chat/completions'):
        peer = [{'kind': 'model', 'path': path, 'seq': 1}]

        def row(client, ctx):
            if fresh:
                peer.append({'kind': 'model', 'path': path, 'seq': 2})
            result = core.judge_run({'state': worker}, baseline)
            if ctx['negative'] and result[0] == 'pass':
                return core.judge_run({'state': worker}, False)
            return result

        return model_check(None, {}, 'meals:meals-log-estimate', lambda: peer,
                           negative, {'meals:meals-log-estimate': row})

    def test_only_new_receipts_are_recorded(self):
        result = self.run_row()
        self.assertTrue(result['pairMemberProven'])
        self.assertEqual([r['seq'] for r in result['receipts']], [2])

    def test_previous_job_receipt_cannot_prove_this_job(self):
        self.assertFalse(self.run_row(fresh=False)['pairMemberProven'])

    def test_receipt_from_wrong_endpoint_cannot_prove_job(self):
        self.assertFalse(self.run_row(path='/v1/embeddings')['pairMemberProven'])

    def test_control_requires_good_baseline_and_failed_result(self):
        self.assertTrue(self.run_row(negative=True)['controlDetected'])
        self.assertFalse(self.run_row(negative=True, baseline=False)['controlDetected'])
        self.assertFalse(self.run_row(negative=True, worker='failed')['controlDetected'])
        self.assertFalse(self.run_row(negative=True, fresh=False)['controlDetected'])

    def test_peer_restart_or_history_loss_is_refused(self):
        snapshots = iter([[{'seq': 1}], []])
        with self.assertRaises(RuntimeError):
            model_check(None, {}, 'test', lambda: next(snapshots),
                        checks={'test': lambda c, ctx: ('pass', '')})


if __name__ == '__main__':
    unittest.main()
