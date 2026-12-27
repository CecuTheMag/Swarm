#!/bin/bash
# Gives a server the key its restored data is sealed with (spec 0054, docs/restore.md):
# decrypts the key that lies beside every dump, on this machine, and adds it to the
# server's ~/swarm.env after the one it has. Never prints it.
#   scripts/data-key.sh user@host FILE.key.age
#   BACKUP_KEY=FILE        the owner's age key (~/.config/swarm/backup.key)
set -euo pipefail
SERVER=${1:?usage: data-key.sh user@host FILE.key.age}
FILE=${2:?usage: data-key.sh user@host FILE.key.age}
KEY=${BACKUP_KEY:-$HOME/.config/swarm/backup.key}
[ -s "$KEY" ] || { echo "no age key at $KEY (set BACKUP_KEY)" >&2; exit 1; }
[ -s "$FILE" ] || { echo "no file $FILE" >&2; exit 1; }
if command -v age >/dev/null 2>&1; then
	data=$(age --decrypt --identity "$KEY" "$FILE")
else
	full() { echo "$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"; }
	data=$(docker run --rm -v "$(full "$KEY"):/key:ro" -v "$(full "$FILE"):/file:ro" postgres:18-alpine \
		sh -c 'apk add --quiet --no-cache age >/dev/null && age --decrypt --identity /key /file')
fi
[[ $data =~ ^[A-Za-z0-9+/=,]{44,}$ ]] || { echo "$FILE holds no data key" >&2; exit 1; }
# shellcheck disable=SC2016 # expanded on the server
printf '%s\n' "$data" | ssh "$SERVER" 'set -eu; umask 077; IFS= read -r new; touch ~/swarm.env
	has=$(sed -n "s/^SWARM_DATA_KEY=//p" ~/swarm.env)
	case ",$has," in *",$new,"*) echo "the server has this key already"; exit 0 ;; esac
	grep -v "^SWARM_DATA_KEY=" ~/swarm.env > ~/swarm.env.new || true
	echo "SWARM_DATA_KEY=${has:+$has,}$new" >> ~/swarm.env.new
	mv ~/swarm.env.new ~/swarm.env
	echo "the key was added to ~/swarm.env"'
