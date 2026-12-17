# OpenCode Rust server (migration prototype)

This directory is the first isolated Rust service slice for the backend migration described in [the migration plan](../../docs/rust-backend-migration.md).

It deliberately does **not** replace `packages/server`. The current TypeScript server remains authoritative while the Rust implementation establishes its build, HTTP runtime, observability, and shutdown behavior.

## Run

From this directory:

```sh
cargo run
```

The server binds to `127.0.0.1:4097` by default. Override it with `OPENCODE_SERVER_RS_ADDR`.

## Database access

The prototype never creates, migrates, or writes to an OpenCode database. To enable the experimental session read endpoint, set `OPENCODE_SERVER_RS_DATABASE` to the path of an existing OpenCode SQLite database.

The database is opened with SQLite's read-only flag. If the path is missing, the endpoint reports that it is not configured rather than guessing a database location.

## Endpoints

- `GET /health`: liveness response.
- `GET /meta`: prototype identity, package version, and process uptime.
- `GET /__rust/session`: experimental read-only session listing from `session_v2`.

The session endpoint currently supports `project`, `directory`, `subpath`, `parentID` (including `null` for root sessions), `archived`, `search`, `limit` (1–200), and `order` (asc/desc). Cursor requests return HTTP 501 until OpenCode's opaque cursor encoding and anchor behavior are implemented. The response currently includes an empty cursor object and is **not** a drop-in implementation of the production `GET /api/session` contract. It is namespaced to avoid colliding with the official API.

The stored metadata column is intentionally omitted because OpenCode normalizes that field through its session CWD store; returning the raw persisted envelope as public metadata would be incorrect.

## Next slice

Verify this adapter against a copied, synthetic database fixture, then implement the official cursor/filter semantics and normalized metadata before considering any production route integration.
