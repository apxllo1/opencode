# OpenCode Rust server (migration prototype)

This directory is the first isolated Rust service slice for the backend migration described in [the migration plan](../../docs/rust-backend-migration.md).

It deliberately does **not** replace `packages/server`. The current TypeScript server remains authoritative while the Rust implementation establishes its build, HTTP runtime, observability, and shutdown behavior.

## Run

From this directory:

```sh
cargo run
```

The server binds to `127.0.0.1:4097` by default. Override it with `OPENCODE_SERVER_RS_ADDR`.

## Initial endpoints

- `GET /health`: liveness response.
- `GET /meta`: prototype identity, package version, and process uptime.

These endpoints are migration scaffolding, not a claim of compatibility with the production OpenCode protocol. Do not point the desktop or CLI at this server yet.

## Next slice

Add protocol-compatible metadata and read-only session routes using the existing schema and database contracts. Before enabling writes, session execution, or tools, establish compatibility fixtures and persistence safeguards.
