import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "parity"))

import f96_real_writes_guest as f  # noqa: E402
import parity_core as core  # noqa: E402


def listing(mid="m1", times=("09:30",), enabled=True):
    return {"medications": [{"id": mid, "scheduleTimes": list(times), "remindersEnabled": enabled}]}


def armed(hhmm="09:30", schedule="s1"):
    return {"pending": {"scheduledFor": f"2026-12-15T{hhmm}:00.000Z", "key": "k"}, "scheduleId": schedule}


class Judges(unittest.TestCase):
    def test_probe_pass_needs_pass_and_no_reason(self):
        self.assertTrue(f.probe_pass(core.PASS, ""))
        self.assertFalse(f.probe_pass(core.FAIL, "HTTP 500"))
        self.assertFalse(f.probe_pass(core.PASS, "odd"))

    def test_control_must_fail_for_the_read_back_reason(self):
        self.assertTrue(f.control_failed_for_the_right_reason(core.FAIL, f.WITHHELD_READ_BACK))
        self.assertFalse(f.control_failed_for_the_right_reason(core.PASS, ""))
        self.assertFalse(f.control_failed_for_the_right_reason(core.FAIL, "HTTP 500"))

    def test_update_judge_sees_the_new_schedule(self):
        self.assertTrue(f.update_judge(listing(), armed(), "m1", ["09:30"]))

    def test_update_judge_accepts_seconds_in_the_listing(self):
        self.assertTrue(f.update_judge(listing(times=["09:30:00"]), armed(), "m1", ["09:30"]))

    def test_update_judge_still_fails_on_other_times_with_seconds(self):
        self.assertFalse(f.update_judge(listing(times=["08:00:00"]), armed(), "m1", ["09:30"]))

    def test_update_judge_fails_on_unchanged_schedule(self):
        self.assertFalse(f.update_judge(listing(times=["08:00"]), armed("08:00"), "m1", ["09:30"]))

    def test_update_judge_fails_when_slot_did_not_move(self):
        self.assertFalse(f.update_judge(listing(), armed("08:00"), "m1", ["09:30"]))

    def test_update_judge_fails_without_a_queue_schedule(self):
        self.assertFalse(f.update_judge(listing(), armed(schedule=None), "m1", ["09:30"]))

    def test_update_judge_disabled_requires_cleared_state(self):
        off = {"pending": None, "scheduleId": None}
        self.assertTrue(f.update_judge(listing(enabled=False), off, "m1", ["09:30"], enabled=False))
        self.assertFalse(f.update_judge(listing(enabled=False), armed(), "m1", ["09:30"], enabled=False))
        self.assertFalse(f.update_judge(listing(enabled=True), off, "m1", ["09:30"], enabled=False))

    def test_update_judge_fails_for_a_missing_medication(self):
        self.assertFalse(f.update_judge({"medications": []}, armed(), "m1", ["09:30"]))

    def test_delivered_judge_needs_every_part(self):
        self.assertTrue(f.delivered_judge(1, True, True, True, True))
        for args in ((0, True, True, True, True), (2, True, True, True, True), (1, False, True, True, True),
                     (1, True, False, True, True), (1, True, True, False, True), (1, True, True, True, False)):
            self.assertFalse(f.delivered_judge(*args), args)

    def test_other_owners_unchanged_catches_a_changed_digest_or_table(self):
        before = {"a": (2, "x"), "b": (0, "y")}
        self.assertTrue(f.other_owners_unchanged(before, dict(before)))
        self.assertFalse(f.other_owners_unchanged(before, {"a": (2, "z"), "b": (0, "y")}))
        self.assertFalse(f.other_owners_unchanged(before, {"a": (3, "x"), "b": (0, "y")}))
        self.assertFalse(f.other_owners_unchanged(before, {"a": (2, "x")}))


class ImportWrites(unittest.TestCase):
    def test_import_ending_every_carried_sign_in_is_declared(self):
        import phase8_rehearsal as p8

        md = {"differ": ["app.better_auth_sessions"], "differCounts": {"app.better_auth_sessions": [91, 0]}}
        self.assertEqual(p8.unexpected_changes(md), [])

    def test_sessions_left_behind_are_still_unexpected(self):
        import phase8_rehearsal as p8

        md = {"differ": ["app.better_auth_sessions"], "differCounts": {"app.better_auth_sessions": [91, 3]}}
        self.assertEqual(p8.unexpected_changes(md), ["app.better_auth_sessions"])


class Catalog(unittest.TestCase):
    class Client:
        def __init__(self, modules):
            self.modules = modules

        def call(self, method, path, body=None, **kw):
            return 200, {"modules": self.modules}

    def test_missing_module_is_a_finding_not_an_install(self):
        ready = [{"id": m, "installedVersion": "1", "enabled": True} for m in f.OPTIONAL_MODULES]
        self.assertEqual(sorted(f.modules_ready(self.Client(ready))), sorted(f.OPTIONAL_MODULES))
        broken = [dict(m) for m in ready]
        broken[1]["installedVersion"] = None
        with self.assertRaises(f.Fail) as caught:
            f.modules_ready(self.Client(broken))
        self.assertIn(broken[1]["id"], str(caught.exception))

    def test_disabled_module_is_a_finding(self):
        mods = [{"id": m, "installedVersion": "1", "enabled": m != "meals"} for m in f.OPTIONAL_MODULES]
        with self.assertRaises(f.Fail):
            f.modules_ready(self.Client(mods))


if __name__ == "__main__":
    unittest.main()
