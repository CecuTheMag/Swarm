-- Asking for an account or a new password, and one-time links for a new password (spec 0044).

CREATE TABLE access_requests (
    id          uuid PRIMARY KEY,
    email       text        NOT NULL,
    name        text        NOT NULL,
    note        text        NOT NULL,
    -- What was asked for. Whether there is an account decides what the answer is.
    kind        text        NOT NULL CHECK (kind IN ('access', 'password')),
    created_at  timestamptz NOT NULL DEFAULT now(),
    -- When the admin last made a link for it.
    answered_at timestamptz
);
CREATE UNIQUE INDEX access_requests_email ON access_requests (lower(email));

CREATE TABLE password_links (
    token_hash bytea PRIMARY KEY,
    -- One per account: a newer link replaces the older one.
    account_id uuid        NOT NULL UNIQUE REFERENCES accounts (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);

INSERT INTO feature_flags (key, enabled, description) VALUES
    ('access_requests', true, 'Искане на достъп и на нова парола от страницата за вход');
