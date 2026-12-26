# Bringing the server back from a backup

What is needed: the age key (`~/.config/swarm/backup.key` on the owner's machine, and its
copy elsewhere), a dump, and this repository. Without the key no backup can be read.

Practise with `just restore-drill user@host`; it changes nothing on the server.
Run `just backup-fetch user@host` regularly: the server's own dumps are lost with its disk.

## The database is damaged, the server is fine

```bash
just restore user@host
```

An older dump: `just restore user@host swarm-2026-12-24T0600.dump.age` (the names are in
`~/swarm-backups` on the server). The site is down while it loads. The previous database
stays on the server as `swarm_before_…`; delete it once all is well, since it takes space.

## The server is gone

1. A machine with Docker, reachable over ssh.
2. `just backup-key user@new`: new backups will be encrypted to the same key.
3. Put `SWARM_SUBMIT_TOKEN=…` (the old password for starting public jobs) and the other
   lines of the old `~/swarm.env` into the new one, if they are known. Otherwise the deploy
   makes a new password.
4. `just deploy user@new`: an empty Рояк is running.
5. Copy the dump there, and put it in place:

   ```bash
   scp ~/swarm-server-backups/swarm-DATE.dump.age user@new:swarm-backups/
   ```

   ```bash
   just restore user@new swarm-DATE.dump.age
   ```

6. What is not in the database: `just deploy-models` (language and speech models),
   `just deploy-update` (the agent's signed update), and the two runtimes
   (`scripts/fetch-python-wasi.sh`, `scripts/fetch-llama-server.sh`).
7. The Caddy in front needs the new server's private CA: `just tls-ca user@new`.
8. Point the domain at the new address.

Accounts, networks, devices, jobs and results come back as they were at the dump. People
sign in with the same passwords.
