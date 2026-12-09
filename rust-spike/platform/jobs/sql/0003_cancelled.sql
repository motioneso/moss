-- A cancelled job state. It is finished, so it carries a finish time and ages out on the same
-- retention as completed and failed rows. Apply with the migration owner. Safe to repeat.
ALTER TABLE moss_queue.jobs DROP CONSTRAINT IF EXISTS jobs_state_check;
ALTER TABLE moss_queue.jobs ADD CONSTRAINT jobs_state_check
    CHECK (state IN ('pending', 'running', 'completed', 'failed', 'cancelled'));
CREATE OR REPLACE FUNCTION moss_queue.stamp_finished() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.state IN ('completed', 'failed', 'cancelled') THEN
        IF TG_OP = 'INSERT' OR OLD.state NOT IN ('completed', 'failed', 'cancelled') OR NEW.finished_at IS NULL THEN
            NEW.finished_at := clock_timestamp();
        END IF;
    ELSE
        NEW.finished_at := NULL;
    END IF;
    RETURN NEW;
END $$;
DROP INDEX IF EXISTS moss_queue.jobs_finished;
CREATE INDEX jobs_finished ON moss_queue.jobs (finished_at) WHERE state IN ('completed', 'failed', 'cancelled');
