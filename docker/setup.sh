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
if [ ! -f "$OUT/doka-config.json" ]; then
  mkdir -p "$OUT/$INSTANCE"
  # Same format as DkEncrypt::generate_random_key(): 32 bytes, base64url, no padding
  CEK="$(head -c 32 /dev/urandom | basenc --base64url | tr -d '=\n')"
  for s in $SERVERS; do
    mkdir -p "$OUT/$INSTANCE/$s"
    printf '%s' "$CEK" > "$OUT/$INSTANCE/$s/cek.key"
    cp "$HERE/log4rs.yaml" "$OUT/$INSTANCE/$s/log4rs.yaml"
  done
  PASSWORD="$(head -c 24 /dev/urandom | basenc --base16 | tr -d '\n')"
  echo "alter role doka password '$PASSWORD';" | pg -d postgres
  sed -e "s|<DOKA_INSTALL_DIR>|/etc/doka|; s|<DOKA_INSTANCE>|$INSTANCE|" \
      -e "s|<DB_HOST>|127.0.0.1|; s|<DB_PORT>|$PG_PORT|; s|<DB_USER>|doka|; s|<DB_PASSWORD>|$PASSWORD|" \
      -e 's|"DB_POOL_SIZE": "10"|"DB_POOL_SIZE": "5"|' \
      -e "s|<AD_DB_NAME>|ad_$INSTANCE|; s|<CS_DB_NAME>|cs_$INSTANCE|; s|<FS_DB_NAME>|fs_$INSTANCE|" \
      -e "s|<KM_PORT>|30040|; s|<SM_PORT>|30050|; s|<AS_PORT>|30060|; s|<DS_PORT>|30070|; s|<FS_PORT>|30080|" \
      -e "s|<HB_PORT>|30090|; s|<TKS_PORT>|40010|" \
      -e "s|<[A-Z]*_HOST>|localhost|" \
      "$SQL/doka-config.json" > "$OUT/doka-config.json.tmp"
  # Written last: its presence means that the configuration is complete
  mv "$OUT/doka-config.json.tmp" "$OUT/doka-config.json"
fi

echo "😎 Ready. Start the servers with: docker compose up -d"
