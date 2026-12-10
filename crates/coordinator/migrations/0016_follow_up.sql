-- Follow-up jobs (spec 0025): a template whose units cannot be compared between devices
-- (a model's writing) runs them with quorum 1; the network's quorum is kept here for
-- the job that checks them, created when this one finishes.
ALTER TABLE jobs ADD COLUMN follow_up_quorum int;
