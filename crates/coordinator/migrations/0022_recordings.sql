-- Spec 0036: which blobs are pieces of a recording, and whose. Their sound is deleted
-- once no job needs it; other blobs (schools, databases) stay. A deleted network's rows
-- stay until the cleaner has deleted their sound, so network_id refers to no table.
CREATE TABLE recordings (
    sha256      text        NOT NULL REFERENCES blobs (sha256) ON DELETE CASCADE,
    network_id  uuid        NOT NULL,
    uploaded_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (sha256, network_id)
);
