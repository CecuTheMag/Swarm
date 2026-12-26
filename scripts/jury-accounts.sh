#!/usr/bin/env bash
# The jury's test logins, one "email password" pair per line, from the file that
# scripts/test-accounts.sh wrote (OUT_DIR, default ~/rojak-jury). It prints passwords: for
# pipes only (`just live-secret`, scripts/live-check.sh).
set -euo pipefail
FILE="${OUT_DIR:-$HOME/rojak-jury}/accounts.env"
[ -f "$FILE" ] || { echo "no $FILE: run 'just test-accounts' first" >&2; exit 1; }
# shellcheck disable=SC1090
. "$FILE"
for role in ADMIN OWNER ADMIN_NET VIEWER; do
  email="${role}_EMAIL" password="${role}_PASSWORD"
  echo "${!email} ${!password}"
done
