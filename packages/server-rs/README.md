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

The session endpoint supports `project`, `directory`, `subpath`, `parentID` (including `null` for root sessions), `archived`, `search`, `limit` (1–200), `order` (asc/desc), and opaque previous/next cursors. Cursor payloads preserve the filters from the page that created them, matching the current TypeScript list behavior. The route remains namespaced and is **not** yet a drop-in implementation of the production `GET /api/session` contract.

Session metadata strips the internal `$opencode_experimental_cwd` field, and legacy revert records are normalized to the current `file` field shape. Other API-level validation and schema parity still need fixture-based verification.

## Next slice

Verify cursor encoding and response parity against the TypeScript server using a copied, synthetic database fixture before considering any production route integration.
