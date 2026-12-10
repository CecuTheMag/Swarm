# Signed agent updates: the owner's steps

How `swarm-agent` updates itself (spec 0022, step 7) and what only the key's owner does.
An installed agent asks its coordinator for `/agent/update/manifest.json` every six hours,
believes it only if the key built into the agent signed it, takes only a newer version,
checks every file's size and SHA-256, runs the new program once, and then replaces itself
and restarts. Agents installed from a package (.deb, .rpm, .pkg, .msi) only show on their
status page that a newer version is out; their package manager installs it.

## Once: the key (owner)

On a computer of your own, not the server:

```
SWARM_UPDATE_PASSWORD='a long passphrase' cargo run -p agent --example update-key -- generate ~/swarm-update-key
```

It prints the public key and writes `update.key` (secret, encrypted with the passphrase)
and `update.pub`. `minisign -G` makes the same files. Keep `update.key` and the
passphrase offline and backed up: a lost key means agents in the field never update
again until reinstalled; a leaked one means someone else could sign. Then, in the
GitHub repository's settings:

- **Variables → `SWARM_UPDATE_KEY`**: the public key (the line it printed). Release builds
  carry it; builds without it never update.
- **Secrets → `UPDATE_SIGNING_KEY`**: the whole content of `update.key`.
- **Secrets → `UPDATE_SIGNING_PASSWORD`**: the passphrase.

Without the secrets a release still builds, unsigned and without an update.

## Each release

1. Raise `version` in the root `Cargo.toml`, merge, and push a tag `agent-v<version>`.
2. The "Agent packages" workflow builds the installers, makes the update directory from
   them (`packaging/update_manifest.py`), signs the manifest, checks that the release's
   own agent accepts the signature, and attaches `swarm-agent-<version>-update.tar.gz`
   to the release.
3. Publish it to the server, where the coordinator serves it (the binaries first, the
   manifest last):

   ```
   just deploy-update swarm-agent-<version>-update.tar.gz user@server
   ```

Installed agents take it within six hours, a few minutes apart. `swarm-agent update`
on any computer says what the coordinator offers.

## If something goes wrong

- An agent refuses anything it cannot verify and keeps running its version; its log
  says why (`agent.log` in its state directory).
- The previous programs stay next to the new ones as `swarm-agent.old` and
  `swarm-tray.old` (`.old.exe` on Windows). To go back by hand: stop the service with
  the system's own tools (`launchctl bootout gui/$(id -u)/swarm-agent`, `systemctl --user
  stop swarm-agent`, `schtasks /End /TN "Swarm agent"`), rename the `.old` files back,
  and start it again. A newer signed release is the usual fix.
- To stop updates on one computer: install again with `--no-updates`.
