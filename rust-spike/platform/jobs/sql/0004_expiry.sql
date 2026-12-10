-- Queued rows that never start expire after 14 days, measured from their first run time.
-- Apply with the migration owner. Safe to repeat.
ALTER TABLE moss_queue.jobs ADD COLUMN IF NOT EXISTS expires_at timestamptz;
UPDATE moss_queue.jobs SET expires_at = run_at + interval '14 days'
    WHERE state = 'pending' AND expires_at IS NULL;
CREATE OR REPLACE FUNCTION moss_queue.stamp_expiry() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.expires_at IS NULL THEN
        NEW.expires_at := NEW.run_at + interval '14 days';
    END IF;
    RETURN NEW;
END $$;
DROP TRIGGER IF EXISTS jobs_stamp_expiry ON moss_queue.jobs;
CREATE TRIGGER jobs_stamp_expiry BEFORE INSERT ON moss_queue.jobs
    FOR EACH ROW EXECUTE FUNCTION moss_queue.stamp_expiry();
CREATE INDEX IF NOT EXISTS jobs_expiry ON moss_queue.jobs (expires_at) WHERE state = 'pending';
