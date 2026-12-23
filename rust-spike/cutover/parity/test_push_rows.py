"""Checker sensitivity for packaged push proof. No database or VM access."""
import unittest

import parity_core as core
from job_rows_push import ROWS, judge_delivery
from phase8_push_linux import judge


class PushReceiptChecks(unittest.TestCase):
    def test_requires_own_receipt_and_saved_key(self):
        run = {'state': 'completed'}
        receipt = {'kind': 'push', 'path': '/push/this-row'}
        self.assertEqual(judge_delivery(run, [receipt], 'notice', 'notice', '/push/this-row')[0], core.PASS)
        for receipts, saved in (([], 'notice'), ([receipt], None), ([receipt], 'other'),
                                ([receipt, receipt], 'notice'),
                                ([{'kind': 'push', 'path': '/push/old-row'}], 'notice')):
            with self.subTest(receipts=receipts, saved=saved):
                self.assertEqual(judge_delivery(run, receipts, saved, 'notice', '/push/this-row')[0], core.FAIL)

    def test_receipt_cannot_hide_failed_job(self):
        receipt = {'kind': 'push', 'path': '/push/this-row'}
        self.assertEqual(judge_delivery({'state': 'failed'}, [receipt], 'notice', 'notice', '/push/this-row')[0], core.FAIL)
        self.assertEqual(judge_delivery(None, [receipt], 'notice', 'notice', '/push/this-row')[0], core.FAIL)

    def test_batch_needs_all_four_unique_rows(self):
        rows = [{'id': rid, 'status': core.PASS} for rid in sorted(ROWS)]
        self.assertEqual(judge(rows), core.PASS)
        self.assertEqual(judge(rows[:-1]), core.INCOMPLETE)
        self.assertEqual(judge(rows + [rows[0]]), core.INCOMPLETE)
        rows[0]['status'] = core.FAIL
        self.assertEqual(judge(rows), core.FAIL)
        rows[0]['status'] = core.INCOMPLETE
        self.assertEqual(judge(rows), core.INCOMPLETE)


if __name__ == '__main__':
    unittest.main()
