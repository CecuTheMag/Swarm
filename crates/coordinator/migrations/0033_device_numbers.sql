-- Spec 0071: a computer with the app has a number of its own in its network, for good.
-- The next one is counted on the network, so a number is never given twice, even after a
-- computer is removed.
ALTER TABLE networks ADD COLUMN numbered integer NOT NULL DEFAULT 0;
ALTER TABLE devices ADD COLUMN number integer;

UPDATE devices d SET number = n.number
FROM (SELECT id, row_number() OVER (PARTITION BY network_id ORDER BY first_seen_at, id) AS number
      FROM devices
      WHERE backend = 'native' AND network_id <> '00000000-0000-0000-0000-000000000001') n
WHERE n.id = d.id;
UPDATE networks n SET numbered = d.most
FROM (SELECT network_id, max(number) AS most FROM devices
      WHERE number IS NOT NULL GROUP BY network_id) d
WHERE d.network_id = n.id;

CREATE UNIQUE INDEX devices_number ON devices (network_id, number);
