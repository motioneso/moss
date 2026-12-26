# Wellness medication reminder activation — JS-591

Ben approved building reminders on 2026-12-12 and confirmed generic owner notifications.
The coordinator clarified that this activates the [approved reminder seam](2026-06-13-p5-wellness-first-optional-module.md),
lines 281–291. The old TypeScript app **never activated reminders**: its manifest declares a
deferred queue, and its integration test asserts that declaration. There is no working sender to
port. Existing medication schedules, reminder opt-in, dose logs and owner-only access are reused.

An active, scheduled medication with reminders enabled arms its next dose. When due, the worker
re-reads the owner's medication and dose logs; an obsolete slot, disabled or removed medication,
or taken/skipped dose sends nothing. A future slot sends nothing early. A due pending dose posts
`Medication reminder` / `It's time for your scheduled medication.` with a link to `/wellness`,
through the existing `notify.post` public host surface. No medicine name, dosage or notes are
copied into notifications. The recipient is the authenticated job actor, never a payload-selected
recipient. The notification service retains its existing module preferences and quiet hours.

Each medication keeps its next slot and last handled slot in an owner-only module database table. A stable
notification event key identifies the medication and scheduled instant; the saved watermark
suppresses repeated sends without resetting read state. Notification and watermark writes share
the host invocation transaction. Delivery failure rolls both back so retry can post once.

Rust's typed queue parameters accept IDs, flags, counts and fixed choices, not arbitrary timestamp
strings. Consequently each reminder payload contains only the medication ID; the authenticated
actor and idempotency key are supplied by the host, the due instant is the queue's `availableAt`,
and the authoritative slot and key are stored in owner-scoped database state. Each medication also
has a daily maintenance schedule on the same queue to arm sparse schedules beyond the nearby-day
lookahead. Handling a due slot arms the next slot. Editing a schedule to add an earlier upcoming dose
replaces a later pending slot; an already-due valid pending slot stays retryable. Creating, editing or listing medications reconciles
scheduling, including opted-in medicines on moved installations. Disabled medications remove their
maintenance schedule using the schedule ID saved when it was created. Medication rows are
locked and reread before reminder state, so a stale list or worker cannot undo a completed disable. Existing export jobs keep their separate handler. No screens are added.
