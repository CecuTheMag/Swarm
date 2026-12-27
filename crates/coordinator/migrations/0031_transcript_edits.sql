-- Spec 0060: what a person changed in a transcript, by its piece. A piece without a row is
-- as the computers heard it.
CREATE TABLE transcript_edits (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    job_id     uuid        NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
    piece      integer     NOT NULL CHECK (piece >= 0),
    -- Sealed (spec 0054).
    text       text        NOT NULL,
    version    integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    updated_at timestamptz NOT NULL DEFAULT now(),
    updated_by uuid        REFERENCES accounts (id) ON DELETE SET NULL,
    UNIQUE (job_id, piece)
);
