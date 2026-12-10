-- Capabilities (spec 0025): what a device can run besides the templates every device
-- runs (`python`: the coding agent's sandbox), and what a job's units need.
ALTER TABLE workers ADD COLUMN capabilities text[] NOT NULL DEFAULT '{}';
ALTER TABLE jobs ADD COLUMN needs text;
