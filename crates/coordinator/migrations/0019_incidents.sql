-- Self-healing (spec 0034): faults the devices of a network found in themselves and what
-- was done about them, kept 30 days.
CREATE TABLE incidents (
    id          uuid        PRIMARY KEY,
    network_id  uuid        NOT NULL REFERENCES networks (id) ON DELETE CASCADE,
    device_id   uuid        NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    at          timestamptz NOT NULL,
    check_name  text        NOT NULL,
    symptom     text        NOT NULL,
    signature   text        NOT NULL,
    actions     text[]      NOT NULL,
    by_layer    text        NOT NULL,
    cause       text,
    explanation text,
    healed      boolean     NOT NULL,
    seconds     integer     NOT NULL CHECK (seconds >= 0),
    received_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX incidents_network_at ON incidents (network_id, at DESC);
