#!/usr/bin/env bash
# Checks the public site the way people use it (spec 0041): pages, models, a sign-in for
# every role, one small job of every kind, and a computer room's worth of connections.
# Run by .github/workflows/live.yml every day, and by hand before a demo:
#
#   bash scripts/live-check.sh                      # the address in deploy/public-address
#   SWARM_URL=https://example.org bash scripts/live-check.sh
#
# JURY_ACCOUNTS holds one "email password" pair per line; when it is not set and
# ~/rojak-jury/accounts.env is there (scripts/test-accounts.sh), the logins come from it.
# Without either, the sign-ins and the jobs are skipped, and it says so. Passwords and
# addresses never appear in the output. SWARM_PYTHON_WASI is the folder of
# scripts/fetch-python-wasi.sh; without it the jobs that run Python are skipped.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export SWARM_URL="${SWARM_URL:-https://$(grep -v '^#' "$ROOT/deploy/public-address" | head -1)}"
if [ -z "${JURY_ACCOUNTS:-}" ]; then
  JURY_ACCOUNTS="$(bash "$ROOT/scripts/jury-accounts.sh" 2>/dev/null || true)"
fi
export JURY_ACCOUNTS
exec cargo run -q --release --manifest-path "$ROOT/Cargo.toml" -p live-check -- "$@"
