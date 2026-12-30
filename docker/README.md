# Doka servers in WSL containers

The five doka servers and Tika run as containers in WSL. They use a PostgreSQL
container that already exists: `aurora-postgres` by default.

| Container | Port |
|---|---|
| `doka-key-manager` | 30040 |
| `doka-session-manager` | 30050 |
| `doka-admin-server` | 30060 |
| `doka-document-server` | 30070 |
| `doka-file-server` | 30080 |
| `doka-tika` | 40010, inside WSL |

The ports are the same from Windows: `http://localhost:30060`, and so on.
Harbor is not included.

## Start and stop

Run these commands in WSL, from `doka.one/docker`.

```bash
./setup.sh                 # first time, and after each code change
docker compose up -d       # start (add --force-recreate after a new setup.sh with the same version)
docker compose ps          # status
docker logs -f doka-document-server
docker compose down        # stop; the data stays in PostgreSQL
```

`setup.sh` needs Rust in WSL and `tika-server-standard-2.2.0.jar` in the `tika` folder
next to `doka.one`. Set `TIKA_JAR` if it is elsewhere.

The image is `doka-one:<version>`. To change the version, edit `[workspace.package]` in the
main `Cargo.toml`, then run `setup.sh` again. The servers and `doka-cli` show it when they
start.

For another PostgreSQL container:

```bash
PG_CONTAINER=my-postgres PG_PORT=5434 ./setup.sh
```

Pass `PG_CONTAINER` on every run. `PG_PORT` counts only on the first one, when
`instance/doka-config.json` is written.

## What setup.sh creates

- In PostgreSQL: the role `doka` and the databases `ad_wsl`, `cs_wsl` and `fs_wsl`. The
  role is not a superuser and is limited to 70 connections, because the server also holds
  other projects. Each doka server opens at most 5 (`DB_POOL_SIZE`), so 25 in total.
- In `docker/instance/`: the configuration, the database password and the key that
  protects the customer keys. Git ignores this folder.

**Back up `docker/instance/`.** Without its `cek.key`, the encrypted data cannot be read.

## Differences from a normal installation

- The accent rules are those of PostgreSQL, not `unaccent_default.rules`. Only the letters
  `ĸ` and `ŉ` are handled differently.
