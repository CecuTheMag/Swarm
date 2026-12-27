-- Spec 0051, for the page of a computer room.
ALTER TABLE devices
    -- The program a device last connected with, to say which computers have an old one.
    ADD COLUMN client_version text,
    -- When a computer that steps aside for whoever uses it last said that it is there;
    -- NULL once it connects to compute.
    ADD COLUMN resting_at timestamptz;
