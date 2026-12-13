-- Which device answers a chat request (spec 0027): a conversation stays on the device
-- that holds its prefix in its model's cache.
ALTER TABLE jobs
    -- Chain hash of the request's messages: a later turn begins with them.
    ADD COLUMN conversation text,
    -- The device that should answer, and until when only it may.
    ADD COLUMN prefer_device uuid,
    ADD COLUMN prefer_until timestamptz;

CREATE INDEX jobs_conversation ON jobs (network_id, conversation) WHERE conversation IS NOT NULL;
