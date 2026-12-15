#!/usr/bin/env python3
"""F96 guest: Finance, Meals and Wellness writes on a moved real-data copy, with controls.

Runs inside the part 8 rehearsal VM on the moved instance, never on a real computer. The writes
come from the rehearsal's declared test account through the installed product's own routes, and
each is read back through the product. Every control withholds only the write and runs the same
judge, which must then fail.

Output is one JSON line of counts, digests, status codes, Postgres error codes, our own table
names, pass/fail and timings. No value from the copy is ever printed: not a name, title, amount,
meal, note or address. Response bodies and psql messages stay out of stdout, and the only place
a failure detail can land is this module's own fixed sentences.
"""
import argparse
import datetime
import json
import os
import re
import secrets
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path("/var/tmp/p8")
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "parity"))

import parity_core as core  # noqa: E402

OPTIONAL_MODULES = ("finance", "meals", "wellness")
# Table families the three modules own. Discovered by name on the copy, so no table is guessed.
FAMILIES = {"finance": "finance\\_%", "meals": "meals\\_%", "wellness": "wellness\\_%"}
MEDICATION_TABLES = ("medications", "medication\\_%")
WITHHELD_READ_BACK = "the write was accepted but the read did not show it"
REMINDER_TITLE = "Medication reminder"
REMINDER_BODY = "It's time for your scheduled medication."


class Fail(RuntimeError):
    """A refusal written by this script: a fixed sentence with codes or counts, never a value."""


# --- judges: pure functions of already-read facts, tested on the host with planted differences ---


def probe_pass(status, reason):
    return status == core.PASS and not reason


def control_failed_for_the_right_reason(status, reason):
    """The withheld write must fail because the read-back lacked the marker, not because a call broke."""
    return status == core.FAIL and reason == WITHHELD_READ_BACK


def medication(listing, mid):
    for m in (listing or {}).get("medications") or []:
        if m.get("id") == mid:
            return m
    return None


def clock_list(value):
    """The listing may return `HH:MM:SS`. Compare on `HH:MM`, the form the request sent."""
    if not isinstance(value, list) or not all(isinstance(t, str) for t in value):
        return None
    return [t[:5] for t in value]


def update_detail(listing, state, mid, times, enabled=True):
    """Each fact the update judge needs, as booleans, so a failure says which part broke."""
    med = medication(listing, mid) or {}
    pending = ((state.get("pending") or {}).get("scheduledFor")) or ""
    return {
        "listed": bool(med),
        "listedTimes": clock_list(med.get("scheduleTimes")) == times,
        "listedEnabled": med.get("remindersEnabled") is enabled,
        "pendingPresent": bool(pending),
        "pendingClockMatches": len(pending) >= 16 and pending[11:16] == times[0],
        "scheduleIdPresent": bool(state.get("scheduleId")),
    }


def update_judge(listing, state, mid, times, enabled=True):
    """The saved schedule and the armed reminder both show the wanted times."""
    d = update_detail(listing, state, mid, times, enabled)
    if not (d["listed"] and d["listedTimes"] and d["listedEnabled"]):
        return False
    if not enabled:
        return not d["pendingPresent"] and not d["scheduleIdPresent"]
    return d["pendingPresent"] and d["pendingClockMatches"] and d["scheduleIdPresent"]


def delivered_judge(notice_saved, api_visible, api_unread, read_after):
    """The saved notice reaches the owner. The worker's own result and watermark are judged by job_rows."""
    return notice_saved and api_visible and api_unread and read_after


DELIVERY_CONTROL_REASON = "run completed but its result is missing"


def delivery_control_failed_right(status, reason):
    """The deleted notice must fail the result check of a run that completed, not a run that never finished."""
    return status == core.FAIL and str(reason).startswith(DELIVERY_CONTROL_REASON)


def control_failed_on(detail, still_true, now_false):
    """A withheld change fails because the named facts differ, while the other facts still hold."""
    return all(detail.get(k) is True for k in still_true) and all(detail.get(k) is False for k in now_false)


def other_owners_unchanged(before, after):
    return sorted(before) == sorted(after) and all(before[t] == after[t] for t in before)


# --- guest plumbing ---


def log_private(text):
    private = ROOT / "private"
    private.mkdir(mode=0o700, exist_ok=True)
    with (private / "f96-error.log").open("a") as f:
        f.write(f"[{time.strftime('%H:%M:%S')}] {text}\n")


def database(dest):
    """Admin database access over the moved server's local socket, the way the rehearsal does it.

    Errors carry only the Postgres error code (VERBOSITY=sqlstate), never the message.
    """
    import phase8_rehearsal_guest as g

    g.admin_psql(dest)  # opens the local trust line and reloads, as the rehearsal does
    db = dest / "database/db"
    port, socket_dir = (db / "postmaster.pid").read_text().splitlines()[3:5]
    env = {**os.environ, "PGHOST": socket_dir, "PGPORT": port, "PGUSER": "moss_admin"}
    psql_bin = str(ROOT / "install/postgres/bin/psql")

    def sql(statement):
        r = subprocess.run([psql_bin, "-d", "moss", "-Atq", "-v", "VERBOSITY=sqlstate", "-v", "ON_ERROR_STOP=1",
                            "-c", statement], capture_output=True, text=True, env=env)
        if r.returncode:
            found = re.search(r"ERROR:\s+([0-9A-Z]{5})", r.stderr)
            raise Fail(f"database statement failed (sqlstate {found.group(1) if found else 'unknown'})")
        return [line for line in r.stdout.splitlines() if line]

    return sql


def quote(value):
    return "'" + str(value).replace("'", "''") + "'"


def module_tables(sql):
    """Our own table names per module, with the column that names the owner."""
    like = " OR ".join(f"c.table_name LIKE '{p}'" for p in [*FAMILIES.values(), *MEDICATION_TABLES])
    rows = sql("SELECT c.table_name, c.column_name FROM information_schema.columns c "
               "JOIN information_schema.tables t ON t.table_schema=c.table_schema AND t.table_name=c.table_name "
               f"WHERE c.table_schema='app' AND t.table_type='BASE TABLE' AND ({like}) "
               "AND c.column_name IN ('owner_user_id','recipient_user_id') ORDER BY 1")
    return [tuple(r.split("|")) for r in rows] + [("notifications", "recipient_user_id")]


def owner_split(sql, tables, uid):
    """Per table, the test account's row count and the digest of every other owner's rows."""
    result = {}
    for table, col in tables:
        owned = int(sql(f"SELECT count(*) FROM app.{table} WHERE {col} = {quote(uid)}")[0])
        others = sql(f"SELECT count(*), md5(coalesce(string_agg(t::text, '|' ORDER BY t::text), '')) "
                     f"FROM app.{table} t WHERE {col} <> {quote(uid)} OR {col} IS NULL")[0].split("|")
        result[table] = {"owned": owned, "others": int(others[0]), "othersDigest": others[1]}
    return result


def catalog_state(client):
    status, catalog = client.call("GET", "/api/modules/catalog-view")
    if status != 200 or not isinstance(catalog, dict):
        raise Fail(f"module catalog returned HTTP {status}")
    found = {m["id"]: m for m in catalog.get("modules", [])}
    report = {}
    for mid in OPTIONAL_MODULES:
        m = found.get(mid) or {}
        report[mid] = {"installedVersion": m.get("installedVersion"), "enabled": bool(m.get("enabled"))}
    return report


def modules_ready(client, required=OPTIONAL_MODULES):
    """Finance and Meals must arrive installed from the move. Any miss is a finding, never installed here."""
    report = catalog_state(client)
    missing = [m for m in required if not (report[m]["installedVersion"] and report[m]["enabled"])]
    if missing:
        raise Fail(f"the move did not bring these modules installed and enabled: {', '.join(missing)}")
    return report


def install_wellness(client):
    """Wellness is not in the old install's module list, so the owner installs it from the catalog.

    This is the same review and execute route the install screen uses. Only an HTTP status is kept.
    """
    reason = core.install_optional(client, ["wellness"]).get("wellness")
    if reason is None:
        return {"installedThroughProductRoute": True}
    found = re.search(r"HTTP (\d{3})", str(reason))
    # Only the step name and HTTP status are kept, never the message text.
    step = str(reason).split(":")[0].split(" HTTP")[0][:40]
    return {"installedThroughProductRoute": False, "httpStatus": int(found.group(1)) if found else None, "step": step}


def wait_modules(client, required=OPTIONAL_MODULES, deadline=300, pause=5):
    """The moved server loads its modules after it answers, so a miss is retried until the deadline."""
    end = time.monotonic() + deadline
    while True:
        try:
            return modules_ready(client, required)
        except Fail:
            if time.monotonic() > end:
                raise
            time.sleep(pause)


def wait_read(client, mid, deadline=180):
    """The module's own read route answers 200 before any write is tried."""
    end = time.monotonic() + deadline
    while True:
        status, _ = core._spec_call(client, f"/api/m/{mid}", core.PROBES[mid]["read"], "f96-warmup")
        if status == 200:
            return
        if time.monotonic() > end:
            raise Fail(f"{mid} read route stayed at HTTP {status}")
        time.sleep(2)


# --- Finance and Meals ---


def write_probe(client, mid, withheld):
    import guest_rehearsal_gaps as gaps

    row = core.Row(f"module:{mid}:write", "modules", mid)
    core.run_probe(gaps.WithheldWrite(client, mid) if withheld else client, [row], mid)
    return row


def module_write(client, sql, tables, uid, mid):
    t0 = time.monotonic()
    own_tables = [t for t in tables if t[0].startswith(f"{mid}_")]
    wait_read(client, mid)
    before = owner_split(sql, own_tables, uid)
    real_rows_present = sum(v["others"] for v in before.values())
    own_before = sum(v["owned"] for v in before.values())
    positive = write_probe(client, mid, False)
    after_write = owner_split(sql, own_tables, uid)
    own_after_write = sum(v["owned"] for v in after_write.values())
    control = write_probe(client, mid, True)
    after_control = owner_split(sql, own_tables, uid)
    own_after_control = sum(v["owned"] for v in after_control.values())
    return {
        "tables": sorted(t[0] for t in own_tables),
        "otherOwnersRowsPresent": real_rows_present,
        "positive": {"status": positive.status, "ownRowsAdded": own_after_write - own_before,
                     "pass": probe_pass(positive.status, positive.reason)},
        "controlWithheldWrite": {"status": control.status, "ownRowsAdded": own_after_control - own_after_write,
                                 "failedForTheRightReason": control_failed_for_the_right_reason(control.status, control.reason)},
        "seconds": round(time.monotonic() - t0, 1),
    }


# --- Wellness ---


def reminder_state(sql, mid):
    rows = sql(f"SELECT state::text FROM app.wellness_medication_reminders WHERE id = {quote(mid)}")
    return json.loads(rows[0]) if rows else {}


def hhmm(delta_minutes):
    return (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(minutes=delta_minutes)).strftime("%H:%M")


def listing(client):
    status, data = client.call("GET", "/api/m/wellness/wellness/medications")
    if status != 200:
        raise Fail(f"medication list returned HTTP {status}")
    return data


def wellness_updates(client, sql):
    """Create, change the schedule, disable. Each change has a withheld-change control on the same judge."""
    first, second = [hhmm(90)], [hhmm(150)]
    s, made = client.call("POST", "/api/m/wellness/wellness/medications", {
        "name": "f96-" + secrets.token_hex(5), "frequencyType": "once_daily",
        "scheduleTimes": first, "remindersEnabled": True})
    if s != 201 or not isinstance(made, dict) or not (made.get("medication") or {}).get("id"):
        raise Fail(f"opted-in medication create returned HTTP {s}")
    mid = made["medication"]["id"]
    detail_create = update_detail(listing(client), reminder_state(sql, mid), mid, first)
    created = update_judge(listing(client), reminder_state(sql, mid), mid, first)
    queue_rows = int(sql("SELECT count(*) FROM moss_queue.jobs WHERE queue LIKE '%wellness-medication-reminder' "
                         f"AND payload->'params'->>'medication-id' = {quote(mid)}")[0])
    schedule_rows = int(sql(f"SELECT count(*) FROM moss_queue.schedules WHERE id = {quote(reminder_state(sql, mid).get('scheduleId'))}")[0])

    # Schedule change. The control reads back without sending the change and asks for the new times.
    control_detail_change = update_detail(listing(client), reminder_state(sql, mid), mid, second)
    control_change = update_judge(listing(client), reminder_state(sql, mid), mid, second)
    s_change, _ = client.call("PATCH", f"/api/m/wellness/wellness/medications/{mid}", {
        "frequencyType": "once_daily", "scheduleTimes": second, "remindersEnabled": True})
    detail_change = update_detail(listing(client), reminder_state(sql, mid), mid, second)
    changed = s_change == 200 and update_judge(listing(client), reminder_state(sql, mid), mid, second)

    # Disable. The control reads back the still-enabled reminder and asks for it to be off.
    control_detail_disable = update_detail(listing(client), reminder_state(sql, mid), mid, second, enabled=False)
    control_disable = update_judge(listing(client), reminder_state(sql, mid), mid, second, enabled=False)
    schedule_id = reminder_state(sql, mid).get("scheduleId")
    s_off, _ = client.call("PATCH", f"/api/m/wellness/wellness/medications/{mid}", {"remindersEnabled": False})
    detail_off = update_detail(listing(client), reminder_state(sql, mid), mid, second, enabled=False)
    disabled = s_off == 200 and update_judge(listing(client), reminder_state(sql, mid), mid, second, enabled=False)
    schedule_rows_left = int(sql(f"SELECT count(*) FROM moss_queue.schedules WHERE id = {quote(schedule_id)}")[0]) if schedule_id else -1
    return {
        "createArmed": {"detail": detail_create, "status": s, "armedAtCreate": created, "queuedJobs": queue_rows, "scheduleRows": schedule_rows,
                        "pass": s == 201 and created and queue_rows >= 1 and schedule_rows == 1},
        "scheduleChange": {"detail": detail_change, "status": s_change, "pass": changed},
        "controlWithheldChange": {"detail": control_detail_change, "judgeFailedAsExpected": not control_change
                                  and control_failed_on(control_detail_change, ("listed", "listedEnabled", "pendingPresent"), ("listedTimes",))},
        "disable": {"detail": detail_off, "status": s_off, "scheduleRowsLeft": schedule_rows_left, "pass": disabled and schedule_rows_left == 0},
        "controlWithheldDisable": {"detail": control_detail_disable, "judgeFailedAsExpected": not control_disable
                                   and control_failed_on(control_detail_disable, ("listed", "listedTimes", "pendingPresent"), ("listedEnabled",))},
    }


def wellness_delivery(client, sql, uid):
    """A due reminder run by the installed worker saves one owner notice, which the owner then reads.

    The delivery judge is the rehearsal's own (job_rows). Its control deletes the saved notice after
    the worker finishes and runs the same judge, which must fail.
    """
    import job_rows

    ctx = {"sql": sql}
    ok_status, _ = job_rows.job_wellness_medication_reminder(client, ctx)
    notice = sql("SELECT id::text FROM app.notifications WHERE module_id = 'wellness' "
                 f"AND recipient_user_id = {quote(uid)} AND title = {quote(REMINDER_TITLE)} "
                 f"AND body = {quote(REMINDER_BODY)} AND href = '/wellness' ORDER BY created_at DESC LIMIT 1")
    visible = unread = read_after = False
    if notice:
        s, shown = client.call("GET", "/api/notifications")
        items = {n.get("id"): n for n in (shown.get("notifications") if isinstance(shown, dict) else None) or []}
        visible = s == 200 and notice[0] in items
        unread = visible and items[notice[0]].get("readAt") is None
        s_read, _ = client.call("PATCH", f"/api/notifications/{notice[0]}/read")
        s2, again = client.call("GET", "/api/notifications")
        items2 = {n.get("id"): n for n in (again.get("notifications") if isinstance(again, dict) else None) or []}
        read_after = s_read == 200 and s2 == 200 and (items2.get(notice[0]) or {}).get("readAt") is not None
    control_status, control_reason = job_rows.job_wellness_medication_reminder(
        client, {"sql": sql, "negative": "wellness-reminder-result"})
    return {
        "workerAndSavedNotice": {"status": ok_status, "noticeVisibleToOwner": visible, "noticeUnread": unread,
                                 "noticeReadAfterMark": read_after,
                                 "pass": ok_status == core.PASS and delivered_judge(bool(notice), visible, unread, read_after)},
        "controlDeletedSavedNotice": {"status": control_status,
                                      "judgeFailedAsExpected": delivery_control_failed_right(control_status, control_reason)},
    }


def section(name, fn):
    """One module's checks. A stop here records that module as failed and lets the others still run."""
    try:
        return fn()
    except Fail as e:
        log_private(f"{name}: {e}")
        return {"pass": False, "stopped": str(e)}
    except Exception as e:  # noqa: BLE001
        log_private(f"{name}: {type(e).__name__}")
        return {"pass": False, "stopped": f"unexpected {type(e).__name__}"}


def promote_test_account(sql, uid):
    """Stand-in. The test account is a member, and installing a module is an admin action.

    The move carries no admin credential into the rehearsal, so the throwaway copy marks the test account
    as an instance admin by SQL. Admin power is configuration only, so reading and writing its own records
    is unchanged. The column is found by name on the copy, never guessed.
    """
    cols = sql("SELECT column_name FROM information_schema.columns WHERE table_schema='app' AND table_name='users' "
               "AND column_name LIKE '%instance%admin%'")
    if len(cols) != 1:
        raise Fail(f"found {len(cols)} admin columns on the users table, expected one")
    sql(f"UPDATE app.users SET {cols[0]} = true WHERE id = {quote(uid)}")


def wellness_ready(client, sql, uid, g, dest, modules):
    """Wellness comes from the catalog. Returns the install facts and a client that may install."""
    facts = {"installedBefore": bool(modules["wellness"]["installedVersion"] and modules["wellness"]["enabled"])}
    if facts["installedBefore"]:
        return facts, client
    promote_test_account(sql, uid)
    facts["testAccountPromotedBySqlStandIn"] = True
    client = g.moved_client(dest)
    facts.update(install_wellness(client))
    if not facts["installedThroughProductRoute"]:
        raise Fail("Wellness is not installed after the move and the product's install route refused it "
                   f"(step '{facts['step']}', HTTP {facts['httpStatus']})")
    return facts, client


def keep(split):
    return {t: (v["others"], v["othersDigest"]) for t, v in split.items()}


def run(dest):
    t0 = time.monotonic()
    import phase8_rehearsal_guest as g

    sql = database(dest)
    client = g.moved_client(dest)
    status, me = client.call("GET", "/api/me")
    uid = ((me.get("user") or me) if isinstance(me, dict) else {}).get("id")
    if status != 200 or not uid:
        raise Fail(f"/api/me returned HTTP {status}")
    out = {}
    modules = wait_modules(client, ("finance", "meals"))
    out["modulesAfterMove"] = modules
    wellness = {}

    def install():
        nonlocal client
        wellness["install"], client = wellness_ready(client, sql, uid, g, dest, modules)
        wait_modules(client)
        return wellness["install"]

    out["wellnessInstall"] = section("wellness install", install)
    tables = module_tables(sql)
    out["tablesWatched"] = {m: len([t for t in tables if t[0].startswith(p)])
                            for m, p in (("finance", "finance_"), ("meals", "meals_"), ("wellness", ("wellness_", "medication")))}
    before = owner_split(sql, tables, uid)
    out["finance"] = section("finance", lambda: module_write(client, sql, tables, uid, "finance"))
    out["meals"] = section("meals", lambda: module_write(client, sql, tables, uid, "meals"))

    def wellness_run():
        if out["wellnessInstall"].get("stopped"):
            raise Fail(out["wellnessInstall"]["stopped"])
        w_tables = [t for t in tables if t[0].startswith(("wellness_", "medication"))]
        w_before = owner_split(sql, w_tables, uid)
        res = {**wellness_updates(client, sql), **wellness_delivery(client, sql, uid)}
        w_after = owner_split(sql, w_tables, uid)
        res["ownRowsAdded"] = sum(v["owned"] for v in w_after.values()) - sum(v["owned"] for v in w_before.values())
        res["realMedicationRowsPresent"] = w_before.get("medications", {}).get("others", 0)
        res["pass"] = (all(res[k]["pass"] for k in ("createArmed", "scheduleChange", "disable", "workerAndSavedNotice"))
                       and all(res[k]["judgeFailedAsExpected"] for k in
                               ("controlWithheldChange", "controlWithheldDisable", "controlDeletedSavedNotice")))
        return res

    out["wellness"] = section("wellness", wellness_run)
    after = owner_split(sql, tables, uid)
    out["otherOwnersUnchanged"] = other_owners_unchanged(keep(before), keep(after))
    out["otherOwnersRowsInTables"] = sum(v["others"] for v in before.values())

    def done(m):
        r = out[m]
        return not r.get("stopped") and r["positive"]["pass"] and r["positive"]["ownRowsAdded"] >= 1 \
            and r["controlWithheldWrite"]["failedForTheRightReason"] and r["controlWithheldWrite"]["ownRowsAdded"] == 0

    out["pass"] = bool(
        done("finance") and done("meals") and out["wellness"].get("pass")
        and out["otherOwnersUnchanged"] and out["otherOwnersRowsInTables"] > 0
        and all(v > 0 for v in out["tablesWatched"].values())
    )
    out["seconds"] = round(time.monotonic() - t0, 1)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--dest", default="auto")
    args = ap.parse_args()
    import phase8_rehearsal_guest as g

    try:
        result = run(g.dest_of(args.dest))
    except Fail as e:
        log_private(str(e))
        result = {"pass": False, "stopped": str(e)}
    except Exception as e:  # noqa: BLE001
        log_private(f"{type(e).__name__}")
        result = {"pass": False, "stopped": f"unexpected {type(e).__name__}"}
    print(json.dumps(result, sort_keys=True), flush=True)
    return 0 if result["pass"] else 1


if __name__ == "__main__":
    sys.exit(main())
