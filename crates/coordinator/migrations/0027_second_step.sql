-- Safer accounts (spec 0052): a code from an authenticator app at sign-in, and a list of
-- where the account is open.
ALTER TABLE accounts
    ADD COLUMN totp_secret    bytea,
    -- Set once a code from the app was accepted; until then the secret counts for nothing.
    ADD COLUMN totp_on_at     timestamptz,
    -- The period of the last code used: a code works once.
    ADD COLUMN totp_last_step bigint;

CREATE TABLE recovery_codes (
    account_id uuid  NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    code_hash  bytea NOT NULL,
    PRIMARY KEY (account_id, code_hash)
);

ALTER TABLE sessions
    -- What the list of sessions names one by; the token's hash stays inside.
    ADD COLUMN id           uuid        NOT NULL DEFAULT gen_random_uuid() UNIQUE,
    ADD COLUMN last_used_at timestamptz NOT NULL DEFAULT now(),
    -- "Firefox · Windows"; empty when the browser does not say.
    ADD COLUMN device       text        NOT NULL DEFAULT '';
UPDATE sessions SET last_used_at = created_at;
