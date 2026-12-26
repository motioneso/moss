"""Record model-job result controls and fresh local-peer receipts.

Adapters provide a client and SQL context for the moved synthetic guest, and
configure the existing parity model fixture. This module never opens keys,
starts a server, or creates an instance.
"""
from unittest.mock import patch


def judge_evidence(status, observations, receipts, negative):
    expected = [{'completed': True, 'resultPresent': True}]
    if negative:
        expected.append({'completed': True, 'resultPresent': False})
    return (status == ('fail' if negative else 'pass')
            and observations == expected and bool(receipts))


def model_check(client, ctx, kind, receipts, negative=False, checks=None):
    """Run an owned row, requiring its saved effect and a new peer receipt.

    `receipts` returns this local peer's cumulative receipt list. Take a fresh
    slice for each row; receipts from previous jobs cannot establish coverage.
    The control first proves the baseline, removes its saved effect through the
    existing parity row, then repeats that row's real read and result judge.
    """
    import parity_core as core
    import job_rows_model as model
    import job_rows_model_features as features

    owned = {
        'host:integrations.classifier-sort': model.job_classifier_sort,
        'meals:meals-log-estimate': features.job_meals_log,
        'meals:meals-meal-job': features.job_meals_swap,
        'meals:meals-plan-day': features.job_meals_plan,
        'meetings:meetings.stop-summary': features.job_meetings_stop,
        'memory:memory.vault-ingest-nudge': model.job_vault_nudge,
        'memory:memory.vault-ingest-sweep': model.job_vault_sweep,
    }
    if checks is not None:
        owned = checks
    if kind not in owned:
        raise ValueError('unsupported moved model kind')
    before = list(receipts())
    observations = []
    real_judge = core.judge_run

    def judge(run, ok, why=''):
        observations.append({'completed': run.get('state') == 'completed',
                             'resultPresent': bool(ok)})
        return real_judge(run, ok, why)

    context = {**ctx, 'negative': model.CONTROL if negative else None}
    with patch.object(core, 'judge_run', judge):
        status, reason = owned[kind](client, context)
    after = list(receipts())
    if after[:len(before)] != before:
        raise RuntimeError('peer receipt history changed during the check')
    expected_path = '/v1/embeddings' if kind.startswith(('memory:', 'notes:')) else '/v1/chat/completions'
    fresh = [r for r in after[len(before):]
             if r.get('kind') == 'model' and r.get('path') == expected_path]
    proven = judge_evidence(status, observations, fresh, negative)
    return {'kind': kind, 'status': status, 'control': negative,
            'resultJudges': observations, 'receipts': fresh,
            'controlDetected': negative and proven,
            'pairMemberProven': proven, 'reason': reason}
