-- Import-owned records for the old app's queue rows. Applied by the bootstrap superuser after
-- the offline migrations. No runtime role gets any access: the owner-approved release step runs
-- as the importer, and reports carry counts only (data rules 120-126).
CREATE SCHEMA IF NOT EXISTS moss_import;
REVOKE ALL ON SCHEMA moss_import FROM PUBLIC;

CREATE TABLE IF NOT EXISTS moss_import.pending_jobs (
    source_installation text NOT NULL,
    source_job_id uuid NOT NULL,
    source_queue text NOT NULL,
    source_state text NOT NULL,
    disposition text NOT NULL CHECK (disposition IN
        ('ready-on-activation', 'needs-reconciliation', 'suppressed', 'visible-history')),
    reason text NOT NULL,
    rust_kind text,
    actor_user_id uuid,
    params jsonb,
    start_after timestamptz,
    retry_limit integer,
    retry_count integer,
    retry_delay integer,
    retry_backoff boolean,
    singleton_key text,
    released_job_id uuid,
    imported_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (source_installation, source_job_id)
);

CREATE TABLE IF NOT EXISTS moss_import.schedules (
    source_installation text NOT NULL,
    source_name text NOT NULL,
    source_key text NOT NULL,
    cron text NOT NULL,
    timezone text,
    disposition text NOT NULL CHECK (disposition IN ('ready-on-activation', 'visible-history')),
    reason text NOT NULL,
    rust_kind text,
    actor_user_id uuid,
    params jsonb,
    released boolean NOT NULL DEFAULT false,
    imported_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (source_installation, source_name, source_key)
);
