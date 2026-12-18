-- Spec 0029: a copy nobody needs any more (another copy decided its unit, or its job
-- ended) is released and its device told to stop.
ALTER TABLE leases DROP CONSTRAINT leases_release_reason_check;
ALTER TABLE leases ADD CONSTRAINT leases_release_reason_check
    CHECK (release_reason IN ('disconnected', 'failed', 'invalid', 'expired', 'unfit', 'cancelled'));
