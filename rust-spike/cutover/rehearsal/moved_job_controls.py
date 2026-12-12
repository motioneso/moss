"""Evidence helpers for jobs on an already moved synthetic instance.

These helpers never boot a guest or count declarations as executions. A checker
control must first accept the completed job's real result, then reject a second
real read after the caller removes that result on the disposable copy.
"""
from pathlib import Path
import sys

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
