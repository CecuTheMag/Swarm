#!/bin/bash
# Copies a server's latest encrypted dump here (`just backup-fetch`), so a dead disk there
# does not take the backups with it. Keeps the newest three it fetched.
#   scripts/backup-fetch.sh user@host [FOLDER]
set -euo pipefail
SERVER=${1:?usage: backup-fetch.sh user@host [FOLDER]}
TO=${2:-$HOME/swarm-server-backups}
mkdir -p "$TO"
name=$(ssh "$SERVER" 'basename "$(readlink -f ~/swarm-backups/latest.dump.age)"')
case $name in swarm-*.dump.age) ;; *) echo "no dump on $SERVER" >&2; exit 1 ;; esac
[ "$name" = "$(basename "$name")" ] || exit 1
# The key its private data is sealed with (spec 0054), encrypted too; older dumps have none.
key=${name%.dump.age}.key.age
if ssh "$SERVER" "test -f ~/swarm-backups/'$key'"; then
	ssh "$SERVER" "cat ~/swarm-backups/'$key'" >"$TO/$key"
	[ "$(head -c 21 "$TO/$key")" = "age-encryption.org/v1" ] || { echo "$key is not encrypted" >&2; exit 1; }
fi
if [ -f "$TO/$name" ]; then
	echo "already here: $TO/$name"
	exit 0
fi
trap 'rm -f "$TO/$name.part"' EXIT
size=$(ssh "$SERVER" "stat -c %s ~/swarm-backups/'$name'")
ssh "$SERVER" "cat ~/swarm-backups/'$name'" >"$TO/$name.part"
[ "$(wc -c <"$TO/$name.part" | tr -d ' ')" = "$size" ] || { echo "the copy is not whole" >&2; exit 1; }
[ "$(head -c 21 "$TO/$name.part")" = "age-encryption.org/v1" ] || { echo "$name is not encrypted" >&2; exit 1; }
mv "$TO/$name.part" "$TO/$name"
# Dated names sort by age; only names of this shape are ever removed.
find "$TO" -maxdepth 1 -name 'swarm-20??-??-??T????.dump.age' | sort -r | tail -n +4 | while read -r old; do
	rm -f "$old" "${old%.dump.age}.key.age"
done
echo "copied: $TO/$name ($(du -h "$TO/$name" | cut -f1 | tr -d ' '))"
