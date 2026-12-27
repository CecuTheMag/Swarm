-- Browsers someone has signed in from (spec 0059). Wrong passwords from elsewhere are counted
-- per e-mail, and whoever knows a teacher's e-mail could keep the teacher out by guessing;
-- a known browser has a count of its own.
CREATE TABLE known_browsers (
    token_hash bytea       PRIMARY KEY,
    account_id uuid        NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);
CREATE INDEX known_browsers_account ON known_browsers (account_id);
