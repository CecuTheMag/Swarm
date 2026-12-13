-- A late result of a unit nothing is compared on (spec 0029): it neither agrees nor
-- disagrees, and changes nobody's standing.
ALTER TABLE leases DROP CONSTRAINT leases_verdict_check;
ALTER TABLE leases ADD CONSTRAINT leases_verdict_check
    CHECK (verdict IN ('agreed', 'disagreed', 'trusted', 'superseded', 'honeypot_ok', 'honeypot_bad'));
