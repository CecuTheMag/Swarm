-- Hourly idle telemetry from native agents (spec 0022): per device of a network, what
-- the computer did each hour, in minutes. Only counts; the public network's devices
-- send none that is kept.
CREATE TABLE device_hours (
    device_id          uuid        NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    hour               timestamptz NOT NULL,
    minutes_on         smallint    NOT NULL CHECK (minutes_on BETWEEN 1 AND 60),
    minutes_idle       smallint    NOT NULL CHECK (minutes_idle >= 0),
    minutes_in_use     smallint    NOT NULL CHECK (minutes_in_use >= 0),
    minutes_computing  smallint    NOT NULL CHECK (minutes_computing BETWEEN 0 AND minutes_on),
    minutes_on_battery smallint    NOT NULL CHECK (minutes_on_battery BETWEEN 0 AND minutes_on),
    idle_after_minutes smallint    NOT NULL CHECK (idle_after_minutes >= 0),
    received_at        timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (device_id, hour),
    CHECK (minutes_idle + minutes_in_use <= minutes_on),
    CHECK (extract(epoch FROM hour)::bigint % 3600 = 0)
);
