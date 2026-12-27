-- Who changed what (spec 0053). Accounts are pointed to, never copied: a deleted account
-- leaves no name behind.
CREATE TABLE journal (
    id         bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at         timestamptz NOT NULL DEFAULT now(),
    -- NULL for what the platform's administrators do.
    network_id uuid        REFERENCES networks (id) ON DELETE CASCADE,
    actor_id   uuid        REFERENCES accounts (id) ON DELETE SET NULL,
    -- The name of the API key that did it, instead of a person.
    actor_key  text,
    action     text        NOT NULL,
    person_id  uuid        REFERENCES accounts (id) ON DELETE SET NULL,
    -- The name of a thing: a school, a key, a computer. Never a person's.
    thing      text,
    detail     text
);
CREATE INDEX journal_network ON journal (network_id, id DESC);
CREATE INDEX journal_at ON journal (at);
CREATE INDEX journal_actor ON journal (actor_id);
CREATE INDEX journal_person ON journal (person_id);
