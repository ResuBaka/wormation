-- Run after the execution data policy has discarded any transient outputs.
-- Late writes invalidate the estimate and enter the bounded reconciliation queue.
CREATE FUNCTION measure_finished_run() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE runs r SET snapshot_bytes=snapshot_size(r)
    WHERE r.tenant_id=NEW.tenant_id AND r.id=NEW.id;
    RETURN NULL;
END $$;
CREATE TRIGGER z_measure_finished_run AFTER UPDATE OF status ON runs
    FOR EACH ROW WHEN (OLD.status IS DISTINCT FROM NEW.status
        AND NEW.status IN ('succeeded','failed','cancelled'))
    EXECUTE FUNCTION measure_finished_run();
