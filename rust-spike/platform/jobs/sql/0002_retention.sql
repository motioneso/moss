-- Finished-job retention. Apply with the migration owner. Safe to repeat.
ALTER TABLE moss_queue.jobs ADD COLUMN IF NOT EXISTS retention_seconds integer NOT NULL DEFAULT 604800
    CHECK (retention_seconds BETWEEN 0 AND 31536000);
ALTER TABLE moss_queue.jobs ADD COLUMN IF NOT EXISTS finished_at timestamptz;
-- Rows finished before this migration start their clock now, so they age out on the default.
UPDATE moss_queue.jobs SET finished_at = clock_timestamp()
    WHERE state IN ('completed', 'failed') AND finished_at IS NULL;
CREATE OR REPLACE FUNCTION moss_queue.stamp_finished() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.state IN ('completed', 'failed') THEN
        IF TG_OP = 'INSERT' OR OLD.state NOT IN ('completed', 'failed') OR NEW.finished_at IS NULL THEN
            NEW.finished_at := clock_timestamp();
        END IF;
    ELSE
        NEW.finished_at := NULL;
    END IF;
    RETURN NEW;
END $$;
DROP TRIGGER IF EXISTS jobs_stamp_finished ON moss_queue.jobs;
CREATE TRIGGER jobs_stamp_finished BEFORE INSERT OR UPDATE ON moss_queue.jobs
    FOR EACH ROW EXECUTE FUNCTION moss_queue.stamp_finished();
CREATE INDEX IF NOT EXISTS jobs_finished ON moss_queue.jobs (finished_at) WHERE state IN ('completed', 'failed');
GRANT DELETE ON moss_queue.jobs TO jarvis_worker_runtime;
