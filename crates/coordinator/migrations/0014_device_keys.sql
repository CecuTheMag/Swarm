-- Device keys (spec 0023, L4): the P-256 public key (uncompressed, 65 bytes) a client id
-- is bound to. Once set, only a proof with this key may use the id.
ALTER TABLE clients ADD COLUMN public_key bytea;
