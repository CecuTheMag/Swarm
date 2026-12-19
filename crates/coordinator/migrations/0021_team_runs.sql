-- One agent made of many computers (spec 0035): a goal split into parts that the
-- network's computers write and check, merged and tested. Each phase is an ordinary job;
-- the run keeps its plan, its steps (the jobs it started) and its result.
CREATE TABLE team_runs (
    id          uuid PRIMARY KEY,
    network_id  uuid        NOT NULL REFERENCES networks (id) ON DELETE CASCADE,
    model       text        NOT NULL,
    goal        text        NOT NULL,
    tests       text,
    status      text        NOT NULL DEFAULT 'planning'
                CHECK (status IN ('planning', 'writing', 'testing', 'repairing', 'done', 'failed')),
    plan        jsonb,
    steps       jsonb       NOT NULL DEFAULT '[]',
    result      jsonb,
    error       text,
    created_at  timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz
);
CREATE INDEX team_runs_by_network ON team_runs (network_id, created_at DESC);
