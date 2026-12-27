-- Spec 0051: which version of the program a device last connected with, so that the page of
-- a computer room can say which computers have an old one.
ALTER TABLE devices ADD COLUMN client_version text;
