-- Spec 0039: how long a network keeps every part of its finished jobs. NULL, as for every
-- network until its owner says otherwise: for good.
ALTER TABLE networks ADD COLUMN keep_units_days integer
    CHECK (keep_units_days BETWEEN 7 AND 3650);

-- When most of a job's units were deleted, and which stayed: those whose number divides by
-- kept_every (known answers, and samples for the verify page).
ALTER TABLE jobs
    ADD COLUMN thinned_at timestamptz,
    ADD COLUMN kept_every integer NOT NULL DEFAULT 1 CHECK (kept_every >= 1);

-- The finished image of a render whose units were deleted.
CREATE TABLE job_images (
    job_id     uuid        PRIMARY KEY REFERENCES jobs (id) ON DELETE CASCADE,
    png        bytea       NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
