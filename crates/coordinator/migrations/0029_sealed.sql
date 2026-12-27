-- Private data sealed in the database (spec 0054): what the server searches by moves out of
-- the values that are sealed.
ALTER TABLE jobs
    -- The model and effort a job used, for estimates of how long the next will take.
    ADD COLUMN model      text,
    ADD COLUMN iterations double precision,
    -- Hashes of the files its units read (tables blobs).
    ADD COLUMN files      text[] NOT NULL DEFAULT '{}';

UPDATE jobs SET
    model = params->>'model',
    iterations = CASE WHEN jsonb_typeof(params->'iterations') = 'number'
                      THEN (params->>'iterations')::float8 END;
UPDATE jobs j SET files = ARRAY(
    SELECT DISTINCT c->>'sha256' FROM jsonb_array_elements(j.params->'chunks') c
    WHERE c->>'sha256' IS NOT NULL)
WHERE j.template = 'asr' AND jsonb_typeof(j.params->'chunks') = 'array';
UPDATE jobs j SET files = ARRAY[u.params->>CASE j.template WHEN 'tt' THEN 'school' ELSE 'database' END]
FROM units u
WHERE u.job_id = j.id AND u.seq = 0 AND j.template IN ('tt', 'sw')
  AND u.params->>CASE j.template WHEN 'tt' THEN 'school' ELSE 'database' END IS NOT NULL;
CREATE INDEX jobs_files ON jobs USING gin (files);

-- The size of a module, which its sealed bytes no longer tell.
ALTER TABLE modules ADD COLUMN size integer;
UPDATE modules SET size = length(bytes);
ALTER TABLE modules ALTER COLUMN size SET NOT NULL;

-- The keys values here are sealed with, by the start of their hash, each with a word sealed
-- by it: a server without the right key says so at start.
CREATE TABLE seal_keys (
    id         bytea PRIMARY KEY,
    word       bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
