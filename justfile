# Common development tasks. Run `just` to list them.

default:
    @just --list

# Start PostgreSQL and Redis.
services:
    docker compose up -d

# Start monitoring and feature-flag services as well.
services-ops:
    docker compose --profile ops up -d

# Run the coordinator (reads .env).
coordinator:
    cargo run -p coordinator

# Run the web app dev server on :7701 (proxies /api and /ws to :7700).
web:
    cd web && pnpm dev

# `url` picks another coordinator, e.g. ws://localhost:7781/ws/worker for `just stack`.
# Run N simulated workers until the queue is empty.
sim n="4" url="ws://localhost:7700/ws/worker":
    cargo run --release -p sim-worker -- --url {{url}} --workers {{n}} --exit-when-idle

# Submit a pi job to the local coordinator.
job units="64" samples="16777216" seed="42":
    curl -sf -X POST localhost:7700/api/jobs -H 'content-type: application/json' \
      -d '{"template":"pi","params":{"units":{{units}},"samples_per_unit":{{samples}},"seed":{{seed}}}}'

# `port` 7781 shares the stack of `just stack` instead of the dev server.
# Serve the web app over HTTPS to devices on the tailnet (WebGPU needs a secure context).
share port="7701":
    tailscale serve --bg {{port}}
    @tailscale serve status

# Submitting jobs needs the password only where the coordinator has one (`just stack`
# does; the dev coordinator opens the public network with SWARM_OPEN_PUBLIC=1 in .env).
# Run `just unshare` after.
# Serve the web app over HTTPS on the public internet, for devices without Tailscale.
share-public port="7701":
    tailscale funnel --bg {{port}}
    @tailscale funnel status

# Stop serving the web app over Tailscale.
unshare:
    tailscale serve reset

# Copy the working tree to a Docker host and (re)start Swarm there on port 7780.
# `server` is user@host; set SWARM_SERVER to skip typing it. Secrets stay on the
# server in ~/swarm.env (the first deploy creates it with a random submit password).
deploy server=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{server}}" || { echo "usage: just deploy user@host (or set SWARM_SERVER)"; exit 1; }
    # Only files that exist (--cached also lists deleted ones), with flags both GNU tar
    # and macOS bsdtar take; COPYFILE_DISABLE keeps macOS ._* metadata files out.
    # The server unpacks with fresh times (-m): the image builds keep cargo's target in a
    # cache, and a file whose time from this machine is older than that cache's build
    # would count as unchanged, so a stale crate would ship.
    git ls-files -z --cached --others --exclude-standard \
      | xargs -0 sh -c 'for f; do if [ -e "$f" ] || [ -L "$f" ]; then printf "%s\0" "$f"; fi; done' sh \
      | COPYFILE_DISABLE=1 tar --null --no-xattrs -T - -cf - \
      | ssh {{server}} 'rm -rf ~/swarm && mkdir -p ~/swarm && tar -xmf - -C ~/swarm'
    ssh {{server}} 'test -f ~/swarm.env || (umask 077 && echo "SWARM_SUBMIT_TOKEN=$(openssl rand -hex 12)" > ~/swarm.env)'
    # What private data is sealed with in the database (spec 0054): made there, never printed.
    ssh {{server}} 'grep -q "^SWARM_DATA_KEY=" ~/swarm.env || (umask 077 && echo "SWARM_DATA_KEY=$(openssl rand -base64 32)" >> ~/swarm.env)'
    # The passwords of the database's two users (spec 0059), the same way.
    ssh {{server}} 'for name in SWARM_DB_PASSWORD SWARM_DB_ADMIN_PASSWORD; do grep -q "^$name=" ~/swarm.env || (umask 077 && echo "$name=$(openssl rand -hex 24)" >> ~/swarm.env); done'
    @ssh {{server}} 'grep -q "^SWARM_BACKUP_RECIPIENT=" ~/swarm.env' || { echo "run 'just backup-key {{server}}' first: backups are encrypted to your key"; exit 1; }
    ssh {{server}} 'cd ~/swarm && SWARM_PATCHED=$(date +%F) docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml --profile public build --pull && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml up -d --remove-orphans'
    # The tunnel of the public address (`just public`), where there is one: it has to follow the proxy
    # to its networks, or the address answers 502.
    ssh {{server}} 'cd ~/swarm && if docker inspect swarm-tailscale-1 >/dev/null 2>&1; then docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml --profile public up -d --no-deps tailscale; fi'

# Whether each service on the server is as much apart as it should be (spec 0058).
apart-check server=env_var_or_default("SWARM_SERVER", ""):
    ssh {{server}} 'sh ~/swarm/scripts/apart-check.sh swarm'

# Spec 0023, acceptance 4: the server stack on this machine, a job through it, and
# packet captures on every hop in which none of its marker values may appear (as CI).
capture-check:
    scripts/capture-check.sh

# The private CA of the server's internal TLS (spec 0023), for the Caddy in front of it:
# `just tls-ca > swarm-ca.pem`, then deploy/front-proxy.caddy points at that file.
tls-ca server=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{server}}" || { echo "usage: just tls-ca user@host (or set SWARM_SERVER)" >&2; exit 1; }
    @ssh {{server}} 'cd ~/swarm && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml exec -T proxy cat /tls/ca.pem'

# The age key the server's backups are encrypted to (spec 0023): the private key is made
# on this machine (~/.config/swarm/backup.key; keep a copy), the public one is added to
# the server's ~/swarm.env.
backup-key server=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{server}}" || { echo "usage: just backup-key user@host (or set SWARM_SERVER)"; exit 1; }
    recipient=$(sh scripts/backup-key.sh ~/.config/swarm/backup.key) \
      && ssh {{server}} "grep -q '^SWARM_BACKUP_RECIPIENT=' ~/swarm.env 2>/dev/null || (umask 077 && echo SWARM_BACKUP_RECIPIENT=$recipient >> ~/swarm.env)" \
      && echo "backups on {{server}} are encrypted to $recipient"

# `--test` fetches the tiny test model the browser tests use instead.
# Model files of the catalog (spec 0017) into models/, each checked against its SHA-256.
models *args:
    python3 scripts/models.py {{args}}

# Only what changed is sent; run `just models` first.
# Copy the model files to the server (the coordinator serves them from ~/swarm-models).
# The files are made world-readable: the coordinator container runs as `nobody`, and the
# downloaded files are mode 600. If Docker created ~/swarm-models as root before the first
# copy, remove that empty folder on the server first (`rmdir ~/swarm-models`), then
# restart the coordinator so it sees the new folder.
deploy-models server=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{server}}" || { echo "usage: just deploy-models user@host (or set SWARM_SERVER)"; exit 1; }
    rsync -a --delete --exclude 'hf-internal-testing/' --exclude 'Xenova/' --exclude 'images/' models/ {{server}}:swarm-models/
    ssh {{server}} 'chmod -R a+rX ~/swarm-models'

# Publishes a release's signed agent update (spec 0022, step 7): the release's
# swarm-agent-VERSION-update.tar.gz, into the directory the coordinator serves at
# /agent/update/. The binaries go first and the manifest last, so an agent never sees a
# manifest whose files are not there yet.
deploy-update tarball server=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{server}}" || { echo "usage: just deploy-update FILE user@host (or set SWARM_SERVER)"; exit 1; }
    @tar -tzf {{tarball}} | grep -qx './manifest.json.minisig' || { echo "{{tarball}} has no signature: not publishing"; exit 1; }
    scp {{tarball}} {{server}}:swarm-agent-update.tar.gz
    ssh {{server}} 'set -e; rm -rf ~/swarm-agent-update.new; mkdir -p ~/swarm-agent-update.new ~/swarm-agent-updates; \
      tar -xzf ~/swarm-agent-update.tar.gz -C ~/swarm-agent-update.new; \
      rsync -a --exclude "manifest.json*" ~/swarm-agent-update.new/ ~/swarm-agent-updates/; \
      rsync -a --delete ~/swarm-agent-update.new/ ~/swarm-agent-updates/; \
      chmod -R a+rX ~/swarm-agent-updates; rm -rf ~/swarm-agent-update.new ~/swarm-agent-update.tar.gz'

# The platform admin on the deployed server (spec 0010): prints a new random password
# once, on the server's terminal only. Run it again to reset a forgotten password.
admin-create email server=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{server}}" || { echo "usage: just admin-create EMAIL user@host (or set SWARM_SERVER)"; exit 1; }
    ssh -t {{server}} 'cd ~/swarm && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml exec coordinator coordinator admin-create {{email}}'

# Switches off the second step at sign-in (spec 0052) of an account, for an administrator
# who lost both the phone and the recovery codes. Its sessions end; the password stays.
second-step-off email server=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{server}}" || { echo "usage: just second-step-off EMAIL user@host (or set SWARM_SERVER)"; exit 1; }
    ssh -t {{server}} 'cd ~/swarm && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml exec coordinator coordinator second-step-off {{email}}'

# Copies the documentation, the presentation and the brochure PDFs to the repository root.
materials:
    bash scripts/materials.sh

# One test account per role for the jury (owner, admin and viewer of a network), made
# through the server's API and filled into the documentation outside the repository
# (scripts/test-accounts.sh explains what it needs).
test-accounts:
    bash scripts/test-accounts.sh

# The public address, one setting for the site, apps, links, QR code and server
# (deploy/public-address, spec 0042). `just public-address` prints it, `just public-address
# NAME` moves everything to NAME; docs/public-address.md says what is left to do by hand.
public-address *name:
    @{{ if name == "" { "node scripts/public-address.mjs" } else { "node scripts/public-address.mjs set " + name } }}

# Uses the public site from outside the way people do: pages, every role, a small job of
# every kind (spec 0041). The same check runs daily in CI.
live-check *args:
    bash scripts/live-check.sh {{args}}

# Gives the daily check in CI the test accounts, from the file of `just test-accounts`.
# Run it again after `just rotate-jury`.
live-secret:
    bash scripts/jury-accounts.sh | gh secret set JURY_ACCOUNTS

# New passwords for the jury's test accounts on the server, the jury's documentation
# rebuilt with them (scripts/rotate-jury.sh). Nothing goes into the repository.
rotate-jury:
    bash scripts/rotate-jury.sh

# A new password for one account on the server, printed once there; its sessions end.
password-reset email server=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{server}}" || { echo "usage: just password-reset EMAIL user@host (or set SWARM_SERVER)"; exit 1; }
    ssh -t {{server}} 'cd ~/swarm && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml exec coordinator coordinator password-reset {{email}}'

# The documentation PDF with the authors' details and the test logins filled in, built
# outside the repository (scripts/build-documentation.sh says where it reads them from).
documentation:
    bash scripts/build-documentation.sh

# The public copy the repository keeps (no phone numbers, no passwords); `just materials` after.
documentation-public:
    PUBLIC=1 OUT_DIR="$(mktemp -d)" bash scripts/build-documentation.sh

# docs/user-guide.pdf from the site's /guide page.
user-guide:
    bash scripts/build-user-guide.sh

# The competition's archive, named by the project's registration number.
archive number video="":
    python3 scripts/build-archive.py {{number}} {{video}}

# Public HTTPS for the deployed server through Tailscale Funnel. The first run prints a
# login link that adds the server to your tailnet; run it again to get the address.
public server=env_var_or_default("SWARM_SERVER", ""):
    ssh {{server}} 'sh ~/swarm/deploy/tailscale/public.sh'

# The fallback for a demo when the server or its connection is down (docs/competition/demo-day.md).
# Kept apart from the dev services; the submit password is in ~/swarm.env, created on
# first use.
# The whole server stack on this machine: http://localhost:7781 here, HTTPS with the
# private CA on port 7780 for other machines. Its backups are encrypted to a key of this
# machine's (~/.config/swarm/stack-backup.key).
stack:
    test -f ~/swarm.env || (umask 077 && echo "SWARM_SUBMIT_TOKEN=$(openssl rand -hex 12)" > ~/swarm.env)
    grep -q '^SWARM_DATA_KEY=' ~/swarm.env || echo "SWARM_DATA_KEY=$(openssl rand -base64 32)" >> ~/swarm.env
    for name in SWARM_DB_PASSWORD SWARM_DB_ADMIN_PASSWORD; do grep -q "^$name=" ~/swarm.env || echo "$name=$(openssl rand -hex 24)" >> ~/swarm.env; done
    grep -q '^SWARM_BACKUP_RECIPIENT=' ~/swarm.env \
      || echo "SWARM_BACKUP_RECIPIENT=$(sh scripts/backup-key.sh ~/.config/swarm/stack-backup.key)" >> ~/swarm.env
    docker compose -p swarm-stack --env-file ~/swarm.env -f deploy/compose.server.yaml up -d --build --remove-orphans

# Rehearses the demo without internet on the stack of `just stack`, twice, with the server's
# parts crashing on purpose (spec 0070). It signs in as an account of its own on that stack,
# whose password is new each time and kept nowhere.
offline-demo:
    #!/usr/bin/env bash
    set -euo pipefail
    export OFFLINE_EMAIL=offline@swarm.test
    OFFLINE_PASSWORD=$(docker exec swarm-stack-coordinator-1 coordinator admin-create "$OFFLINE_EMAIL" \
      | sed -n 's/.*with the password: //p')
    export OFFLINE_PASSWORD
    for round in 1 2; do echo "Round $round"; node scripts/offline-demo.mjs; done

# Stop the stack of `just stack` (its data stays).
stack-down:
    docker compose -p swarm-stack --env-file ~/swarm.env -f deploy/compose.server.yaml down

# Simulated CPU workers on the deployed server (0 stops them).
fleet n="4" server=env_var_or_default("SWARM_SERVER", ""):
    ssh {{server}} 'cd ~/swarm && SIM_WORKERS={{n}} docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml --profile fleet up -d sim {{ if n == "0" { "--scale sim=0" } else { "" } }}'

# For the live demo (docs/competition/demo-day.md); it stops by itself once blocked.
# A device that makes up every result joins the server's grid and is caught (spec 0004).
cheater server=env_var_or_default("SWARM_SERVER", ""):
    ssh {{server}} 'docker run --rm --network swarm_inside --volume swarm_tls:/tls:ro --label com.centurylinklabs.watchtower.enable=false swarm-coordinator sim-worker --url wss://coordinator:7700/ws/worker --ca /tls/ca.pem --cheat-rate 1 --delay-ms 1000'

# Restores the server's latest nightly dump into a scratch database and compares row
# counts with the live one (deploy/backup). The live database is only read. The dump is
# decrypted with this machine's backup key, sent over ssh and never stored there.
backup-check server=env_var_or_default("SWARM_SERVER", "") key="~/.config/swarm/backup.key":
    @test -n "{{server}}" || { echo "usage: just backup-check user@host (or set SWARM_SERVER)"; exit 1; }
    ssh {{server}} 'cd ~/swarm && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml exec -T backup sh /scripts/restore-check.sh' < {{key}}

# Kills the coordinator and the database, cuts the network and fills the disk, each in the middle
# of a job of 1,000 simulated devices on this machine (spec 0069). About four minutes.
fault-drill *args:
    cargo build --release -p coordinator -p sim-worker
    python3 scripts/fault-drill.py {{args}}

# Brings the server's latest backup back to life on this machine and says how long it took
# (spec 0040). The server is only read; everything decrypted is deleted at the end.
restore-drill from=env_var_or_default("SWARM_SERVER", ""):
    @test -n "{{from}}" || { echo "usage: just restore-drill user@host (or a dump file)"; exit 1; }
    scripts/restore-drill.sh {{from}}

# Copies the server's latest dump, still encrypted, to this machine: the server's own
# copies are lost with its disk. Keeps the newest three here.
backup-fetch server=env_var_or_default("SWARM_SERVER", "") to="~/swarm-server-backups":
    @test -n "{{server}}" || { echo "usage: just backup-fetch user@host (or set SWARM_SERVER)"; exit 1; }
    bash scripts/backup-fetch.sh {{server}} {{to}}

# Puts the server's latest dump (or another in its ~/swarm-backups) in place of its
# database: docs/restore.md. The database that was there is kept under another name.
[confirm("Replace the server's database with a backup? The site stops for some minutes. (y/N)")]
restore server dump="latest.dump.age" key="~/.config/swarm/backup.key":
    ssh {{server}} 'cd ~/swarm && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml stop coordinator'
    ssh {{server}} 'cd ~/swarm && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml exec -T backup sh /scripts/restore.sh /backups/{{dump}}' < {{key}}; \
      status=$?; ssh {{server}} 'cd ~/swarm && docker compose --env-file ~/swarm.env -f deploy/compose.server.yaml start coordinator'; exit $status

# Gives a new server the key that restored data is sealed with (spec 0054): the FILE.key.age
# that lies beside the dump. docs/restore.md says when.
data-key server file:
    scripts/data-key.sh {{server}} {{file}}

# The releases come from the "Agent packages" workflow, which builds all three systems.
# swarm-agent's installers for this machine, into dist/ (packaging/, spec 0022).
package:
    {{ if os() == "macos" { "sh packaging/macos.sh" } else if os() == "windows" { "pwsh packaging/windows.ps1" } else { "sh packaging/linux.sh" } }}

# Per-device speed of completed pi units.
bench-report:
    docker compose exec -T postgres psql -U swarm swarm < deploy/sql/benchmarks.sql

# Everything CI checks, except browser tests.
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --all-features -- -D warnings
    cargo nextest run --workspace --all-features
    cd web && pnpm check && pnpm lint && pnpm test:unit --run

# Build the example programs (spec 0012) and check each as an upload would.
programs:
    cd examples/programs && cargo build --release
    for module in examples/programs/target/wasm32-unknown-unknown/release/*.wasm; do \
      cargo run -q -p programs --features cli -- check "$module"; done

# Check a program and run one unit of it, e.g. `just run-program primes.wasm --index 3`.
run-program module *args:
    cargo run -q --release -p programs --features cli -- run {{module}} {{args}}

# Browser tests against the real coordinator: Chromium with WebGPU (SwiftShader) and
# without, and Firefox. WebKit needs Ubuntu's libraries: see `e2e-webkit`.
e2e:
    cd web && pnpm exec playwright test --project webgpu --project cpu --project firefox

# All four browsers in about half the time: two runs at once, each with its own coordinator,
# site and database. For a computer with 8 cores or more.
[macos]
e2e-halves:
    docker exec swarm-postgres-1 createdb -U swarm swarm_e2e_1 2>/dev/null || true
    cargo build -p coordinator
    cd web && pnpm build
    cd web && export E2E_BUILT=1 && \
      { E2E_SLOT=1 pnpm exec playwright test --project cpu --project webkit > test-results-1.log 2>&1 & } && \
      other=$! && status=0 && \
      { pnpm exec playwright test --project webgpu --project firefox || status=1; } && \
      { wait $other || status=1; } && cat test-results-1.log && rm test-results-1.log && exit $status

# The guide's videos (spec 0050): records the finished site with real devices and models, and
# writes web/static/videos. `just videos -g timetable` for one. Needs `just models` first.
[macos]
videos *args:
    docker exec swarm-postgres-1 createdb -U swarm swarm_e2e_4 2>/dev/null || true
    cd web && pnpm build && E2E_SLOT=4 E2E_BUILT=1 caffeinate -i \
      pnpm exec playwright test -c playwright.videos.config.ts {{args}}

# The browser tests in WebKit (Safari's engine). macOS runs WebKit natively; on Linux it
# needs Ubuntu's libraries, so the tests connect to Playwright's container.
[macos]
e2e-webkit:
    cd web && pnpm exec playwright test --project webkit

[linux]
e2e-webkit:
    docker rm -f swarm-pw-webkit >/dev/null 2>&1 || true
    docker run -d --name swarm-pw-webkit --network host --init \
      mcr.microsoft.com/playwright:v1.64.1-noble \
      npx -y playwright@1.64.1 run-server --port 7790 --host 127.0.0.1
    sleep 10
    cd web && PW_TEST_CONNECT_WS_ENDPOINT=ws://127.0.0.1:7790/ pnpm exec playwright test --project webkit; \
      status=$?; docker rm -f swarm-pw-webkit >/dev/null; exit $status
