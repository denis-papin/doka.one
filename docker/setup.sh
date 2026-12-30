#!/bin/bash
# Prepare the doka containers. Run it in WSL. It is safe to run it again:
# existing databases, passwords and keys are kept, and only the image is rebuilt.
#
#   PG_CONTAINER   container of the existing PostgreSQL     (default: aurora-postgres)
#   PG_PORT        its port, seen from WSL                  (default: 5433)
set -euo pipefail

PG_CONTAINER="${PG_CONTAINER:-aurora-postgres}"
PG_PORT="${PG_PORT:-5433}"
INSTANCE=wsl
SERVERS="key-manager session-manager admin-server document-server file-server"

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$HERE")"
SQL="$ROOT/doka-one-installer/resources"
OUT="$HERE/instance"
export PATH="$HOME/.cargo/bin:$PATH"
# Out of the repository: its target/ folder holds the Windows build
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/doka-one/target}"

# psql as the administrator of the container, through its local socket (no password needed)
pg() { docker exec -i "$PG_CONTAINER" sh -c 'exec psql -X -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" "$@"' psql "$@"; }

stop() { echo "💣 $*" >&2; exit 1; }

# The secrets are readable by their owner only, and the containers run as the user 1000
[ "$(id -u)" = 1000 ] || stop "run this script as the user 1000, the user of the containers"

echo "🚀 1/4 Build the servers"
# Dev profile: it is already optimized (opt-level 2 in Cargo.toml) and compiles faster
(cd "$ROOT" && cargo build $(printf -- '-p %s ' $SERVERS doka-cli))

# The version of Cargo.toml names the image. compose.yaml reads it in .env
VERSION="$(cd "$ROOT" && cargo pkgid -p doka-cli)"
VERSION="${VERSION##*[@#]}"

echo "🚀 2/4 Build the image doka-one:$VERSION"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
for b in $SERVERS doka-cli; do install -m 755 "$CARGO_TARGET_DIR/debug/$b" "$STAGE/$b"; done
docker build -q -t "doka-one:$VERSION" -f "$HERE/Dockerfile" "$STAGE"
echo "DOKA_VERSION=$VERSION" > "$HERE/.env"

echo "🚀 3/4 Prepare the databases in $PG_CONTAINER"
if [ "$(pg -d postgres -At -c "select 1 from pg_roles where rolname = 'doka'")" != 1 ]; then
  # Not a superuser: this PostgreSQL also holds databases of other projects
  pg -d postgres -c "create role doka login nosuperuser nocreatedb nocreaterole connection limit 70"
fi
for kind in ad cs fs; do
  db="${kind}_${INSTANCE}"
  if [ "$(pg -d postgres -At -c "select 1 from pg_database where datname = '$db'")" != 1 ]; then
    pg -d postgres -c "create database $db owner doka encoding 'UTF8' template template0"
  fi
  # The extensions are created by the administrator, everything else belongs to doka
  if [ "$(pg -d "$db" -At -c "select count(*) from pg_extension where extname in ('unaccent', 'pg_trgm')")" != 2 ]; then
    # Keep the accent rules shipped with PostgreSQL: unaccent_default.rules would have to be
    # copied into the container, and would be lost each time the container is recreated.
    # unaccent_lower() returns the same text with both, except for the letters ĸ and ŉ.
    grep -v '^ALTER TEXT SEARCH DICTIONARY' "$SQL/40.1_create_function.ddl" | pg -d "$db" -1 -f -
  fi
  { echo "set role doka;"; cat "$SQL/40.2_create_function.ddl"; } | pg -d "$db" -1 -f -
done
for schema in dokaadmin dokasys keymanager; do
  if [ "$(pg -d "ad_$INSTANCE" -At -c "select 1 from pg_namespace where nspname = '$schema'")" != 1 ]; then
    { echo "set role doka;"
      sed -E 's/AUTHORIZATION postgres/AUTHORIZATION doka/; /^COMMENT ON EXTENSION/d' "$SQL/schema_$schema.ddl"
    } | pg -d "ad_$INSTANCE" -1 -f -
  fi
done

echo "🚀 4/4 Write the configuration in $OUT"
CONFIG="$OUT/doka-config.json"
SECRETS="$OUT/doka-secrets"
BACKUP=""

# The five servers share one key: it is the same in each old cek.key file
read_old_key() {
  local first="$OUT/$INSTANCE/key-manager/cek.key" s
  for s in $SERVERS; do
    cmp -s "$first" "$OUT/$INSTANCE/$s/cek.key" || stop "the cek.key files of $OUT/$INSTANCE are missing or different"
  done
  # The old servers used the line break as a part of the key
  [ "$(wc -l < "$first")" = 0 ] || stop "$first ends with a line break: its data cannot be read with the new format"
  cat "$first"
}

# A constant of the old configuration, which has one profile and one constant per line
old_constant() { grep -oP "^\s*\"$1\"\s*:\s*\"\K[^\"]*" "$CONFIG" || stop "$1 not found in $CONFIG"; }

if [ ! -f "$CONFIG" ] || grep -q '"app.ek"' "$CONFIG"; then
  if [ -f "$CONFIG" ]; then
    echo "Move the existing configuration to the format of doka 0.9.1"
    CEK="$(read_old_key)"
    PASSWORD="$(old_constant DB_PASSWORD)"
    DB_HOST="$(old_constant DB_HOST)"
    PG_PORT="$(old_constant DB_PORT)"
    DB_USER="$(old_constant DB_USER)"
    DB_POOL_SIZE="$(old_constant DB_POOL_SIZE)"
    BACKUP="$OUT/backup-$(date +%Y%m%d-%H%M%S)"
    (umask 077 && mkdir "$BACKUP" && cp -p "$CONFIG" "$BACKUP/" && cp -rp "$OUT/$INSTANCE" "$BACKUP/")
  else
    # Same format as DkEncrypt::generate_random_key(): 32 bytes, base64url, no padding
    CEK="$(head -c 32 /dev/urandom | basenc --base64url | tr -d '=\n')"
    PASSWORD="$(head -c 24 /dev/urandom | basenc --base16 | tr -d '\n')"
    DB_HOST=127.0.0.1
    DB_USER=doka
    DB_POOL_SIZE=5
    echo "alter role doka password '$PASSWORD';" | pg -d postgres
  fi
  for s in $SERVERS; do
    mkdir -p "$OUT/$INSTANCE/$s"
    [ -f "$OUT/$INSTANCE/$s/log4rs.yaml" ] || cp "$HERE/log4rs.yaml" "$OUT/$INSTANCE/$s/log4rs.yaml"
  done
  (umask 077 && cat > "$SECRETS.tmp" <<EOF
# Secrets of doka. Never put this file in git nor in a shared folder.
DOKA_CEK=$CEK
DOKA_DB_PASSWORD=$PASSWORD
EOF
  )
  mv "$SECRETS.tmp" "$SECRETS"
  sed -e "s|<INSTANCE>|$INSTANCE|g" \
      -e "s|<DB_HOST>|$DB_HOST|; s|<DB_PORT>|$PG_PORT|; s|<DB_USER>|$DB_USER|; s|<DB_POOL_SIZE>|$DB_POOL_SIZE|" \
      "$HERE/doka-config.template.json" > "$CONFIG.tmp"
  # Written last: its presence means that the configuration is complete
  mv "$CONFIG.tmp" "$CONFIG"
  for s in $SERVERS; do rm -f "${OUT:?}/${INSTANCE:?}/${s:?}/cek.key"; done
fi

echo "😎 Ready. Start the servers with: docker compose up -d"
if [ -n "$BACKUP" ]; then
  echo "⚠️ The old configuration, with its password and key, is in $BACKUP."
  echo "   Restart the servers with: docker compose up -d --force-recreate"
  echo "   Delete this folder once they work."
fi
