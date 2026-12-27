#!/bin/sh
# Two users of the database (spec 0059). `swarm`, which PostgreSQL was made with, may do
# anything on the database server, also read its files and run programs; the backups use it.
# The coordinator, which the internet talks to, is `swarm_app`: it owns Swarm's tables and
# nothing else. Run at every start (compose.server.yaml), so a server from before, a restored
# dump and changed passwords in ~/swarm.env all end up the same.
#
# Connects over the container's own socket. Tries until it has worked: on the first start of
# all, PostgreSQL starts twice.
set -u
until psql --quiet --username swarm --dbname swarm --set ON_ERROR_STOP=1 --single-transaction \
  >/dev/null 2>/tmp/roles.log <<'SQL'
\getenv app SWARM_DB_PASSWORD
\getenv admin SWARM_DB_ADMIN_PASSWORD
SET password_encryption = 'scram-sha-256';
SELECT 'CREATE ROLE swarm_app' WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'swarm_app') \gexec
ALTER ROLE swarm_app LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS PASSWORD :'app';
ALTER ROLE swarm PASSWORD :'admin';
ALTER DATABASE swarm OWNER TO swarm_app;
ALTER SCHEMA public OWNER TO swarm_app;
-- A sequence that belongs to a column goes with its table.
SELECT format('ALTER TABLE %s OWNER TO swarm_app', c.oid::regclass)
  FROM pg_class c
  WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm', 'S')
    AND pg_get_userbyid(c.relowner) <> 'swarm_app'
    AND NOT EXISTS (SELECT 1 FROM pg_depend d
                    WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype IN ('a', 'i'))
  ORDER BY c.relkind = 'S' \gexec
SQL
do
  sleep 1
done
rm -f /tmp/roles.log
echo "roles: the coordinator's user owns its tables and nothing else"
