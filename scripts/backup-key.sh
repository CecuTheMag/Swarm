#!/bin/sh
# The age key pair the server's backups are encrypted to (spec 0023): makes the private
# key at $1 (mode 600) if there is none, and prints its public key. The private key stays
# on this machine; only the public key goes to the server. Uses age-keygen if it is
# installed (`brew install age`), otherwise runs it in a throwaway container.
set -eu
KEY="${1:?usage: backup-key.sh KEY_FILE}"
if [ ! -f "$KEY" ]; then
  mkdir -p "$(dirname "$KEY")"
  umask 077
  if command -v age-keygen >/dev/null 2>&1; then
    age-keygen -o "$KEY" 2>/dev/null
  else
    docker run --rm postgres:18-alpine \
      sh -c 'apk add --quiet --no-cache age >/dev/null && age-keygen 2>/dev/null' > "$KEY.part"
    mv "$KEY.part" "$KEY"
  fi
  echo "new backup key: $KEY (keep a copy somewhere safe: without it no backup can be read)" >&2
fi
recipient=$(sed -n 's/^# public key: //p' "$KEY")
[ -n "$recipient" ] || { echo "$KEY has no public key line" >&2; exit 1; }
echo "$recipient"
