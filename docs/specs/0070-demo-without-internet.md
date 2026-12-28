# 0070: the demo without internet

The room's internet may fail on the day. Phones then cannot join (their browsers compute only
over HTTPS with a certificate they know), but everything else has to work on the laptop alone.

## What

`just stack` (built the day before) runs the whole of Рояк on the laptop, at
`http://localhost:7781`. Its server parts have no way to the internet at all: their networks are
internal (spec 0055). `just offline-demo` rehearses the demo on it, twice. A presenter's browser
and three devices, which can look up no address but this machine's:

1. sign in, make a network, let three devices join by its link;
2. start a picture and show the live view;
3. switch a device off from the panel;
4. crash the coordinator, the database and the proxy, one after the other;
5. the picture is finished, and the live view, never reloaded, shows it with all three devices.

It fails if any step does, or if any page asked another machine for anything.

## Verified by

The two rounds in `docs/measurements.md`.

## Not covered

Phones without internet, a presenter who has not built the stack beforehand, and the laptop
itself failing: for that there is a recording.
