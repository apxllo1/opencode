# Rust backend migration

## Goal

Move the OpenCode agent service and its runtime from TypeScript to Rust while keeping the existing HTTP API, event stream, persisted data, provider behavior, and client compatibility stable during the transition.

This is a backend migration, not a second desktop rewrite. The desktop application already lives in `packages/desktop` as OpenCode (Rune), and the native CLI in `packages/cli-rs` is a Rust HTTP client of the existing TypeScript service.

## Verified starting point

The repository's `dev` branch already contains substantial Rust foundations:

- `packages/desktop`: native Rune desktop and shared Rust crates.
- `packages/cli-rs`: native CLI/TUI, generated API client, event stream, service discovery, client store, and plugin host. Its architecture guide explicitly describes it as a client of the TypeScript server.
- `packages/ai-rs/crates/opencode-ai`: Rust multi-provider AI SDK, intended to stay behaviorally aligned with `packages/ai`.
- `packages/desktop/crates/opencode-kit`: reusable HTTP/SSE/WebSocket client and session/transcript model.
- `packages/desktop/crates/opencode-runtime`: headless runtime primitives and state machines.
- `packages/desktop/crates/opencode-storage`: SQLite and browser storage primitives.
- `packages/desktop/crates/opencode-platform`: OS/WASM platform abstractions.

The remaining major TypeScript backend is split across:

- `packages/server/src`: HTTP API composition, routing, middleware, process/service lifecycle, auth, event feed, pairing, remote access, and transport concerns.
- `packages/core/src`: agent orchestration and domain services. Important areas include sessions, session execution, tools, providers, permissions, MCP, plugins, projects, workspaces, filesystem, PTY, database, jobs, and events.
- `packages/protocol` and `packages/schema`: shared public API and data contracts.
- `packages/ai`: provider and model behavior that must remain aligned with `packages/ai-rs` until the TypeScript implementation can be retired.

## Non-negotiable compatibility rules

1. Keep the current public HTTP routes, request/response schemas, status codes, and error envelopes compatible.
2. Preserve SSE and WebSocket event names, ordering guarantees, reconnection behavior, and payload schemas.
3. Preserve the on-disk database schema and migration history. Do not introduce a parallel store or silently rewrite user data.
4. Keep session IDs, message IDs, tool-call IDs, permission decisions, attachments, and transcript serialization stable.
5. Keep provider defaults, request construction, streaming chunks, retries, usage accounting, and error classification aligned with the current AI SDK.
6. Maintain a TypeScript fallback until Rust parity is demonstrated for each migrated service. Do not switch the default server implementation prematurely.
7. Avoid editing generated API client files by hand. If the public protocol changes, regenerate the clients using the repository's documented workflow.

## Target Rust workspace

The first implementation should be a dedicated workspace at `packages/server-rs`, with small crates and explicit dependency direction. The initial crate boundaries should be:

| Crate | Responsibility |
| --- | --- |
| `opencode-server-contract` | Shared DTOs, error envelopes, route metadata, event names, compatibility codecs |
| `opencode-server-config` | Config loading, precedence, validation, secrets interfaces |
| `opencode-server-store` | Existing database compatibility, transactions, migrations, blob references |
| `opencode-server-events` | Typed event bus, per-session ordering, SSE/WebSocket fan-out |
| `opencode-server-providers` | Adapter layer over `opencode-ai`, model/provider resolution |
| `opencode-server-tools` | Tool registry, validation, execution lifecycle, cancellation |
| `opencode-server-sessions` | Session/message lifecycle, prompt execution, compaction, forks, permissions |
| `opencode-server-runtime` | Application state and orchestration across the domain crates |
| `opencode-server-http` | Axum/Tower HTTP routes, middleware, SSE/WebSocket transport |
| `opencode-server` | Binary, startup/shutdown, service discovery, platform integration |

These are proposed boundaries, not existing crates. Start with the contract and store adapters; do not create empty placeholder crates for every row before their interfaces are understood.

## Migration sequence

### Phase 0 — Contract and behavior inventory

- Export the current protocol route and schema inventory.
- Record the event catalog and transport semantics.
- Map database tables, indexes, migrations, and blob storage.
- Inventory session execution states, tool lifecycle states, and permission transitions.
- Identify every runtime dependency on Node/Bun APIs and every dynamic provider/plugin loading path.
- Capture representative compatibility fixtures from existing behavior without copying secrets or user data.

Deliverable: a checked-in compatibility matrix with a named owner and parity status for each subsystem.

### Phase 1 — Rust service shell

- Add the Rust workspace and one runnable server binary.
- Implement health/readiness, version, and server metadata endpoints first.
- Add structured tracing, graceful shutdown, cancellation, request IDs, and bounded request bodies.
- Reuse existing protocol definitions where possible; avoid a second hand-maintained schema.
- Add a compatibility harness that can send the same request to both servers and compare status, headers, and JSON bodies.

Deliverable: an opt-in Rust server that can start and answer non-mutating metadata requests.

### Phase 2 — Storage and event infrastructure

- Connect to the existing database without changing its schema.
- Implement read-only project/session queries, then transactional writes.
- Implement event serialization and ordered SSE delivery.
- Verify restart recovery and concurrent session access before moving prompt execution.

Deliverable: Rust-backed read APIs and event streaming with unchanged client behavior.

### Phase 3 — AI and tool execution

- Integrate `opencode-ai` behind a server-owned provider interface.
- Port model resolution, credentials, request options, streaming, retries, usage accounting, and error mapping.
- Port tool registration and schema validation before executing tools.
- Implement permission checks, cancellation, timeouts, and durable tool-call state before enabling write-capable tools.
- Keep plugin execution isolated behind an explicit adapter until a Rust-compatible plugin contract exists.

Deliverable: a Rust session can stream a model response and execute a limited, explicitly enabled tool set.

### Phase 4 — Session and domain parity

Port one bounded domain at a time: agents, permissions, prompts, attachments, session history, forks, compaction, MCP, project/workspace services, filesystem, PTY, jobs, and integrations. Each domain must preserve existing schemas and observable behavior before traffic is switched.

Deliverable: parity coverage for the complete server API and the real desktop/CLI clients.

### Phase 5 — Default switch and retirement

- Run both implementations in a controlled compatibility mode.
- Compare response and event traces using synthetic fixtures.
- Exercise long-running sessions, provider failures, restarts, reconnects, and concurrent requests.
- Publish platform-specific builds and rollback instructions.
- Only then make Rust the default and retire TypeScript server code in separate, reviewable changes.

## First vertical slice

The first code change should be a read-only Rust server that exposes health and server metadata, then reads the existing session list through a compatibility-safe storage adapter. This proves the build, runtime, HTTP, configuration, and storage boundaries without risking prompt execution or user data.

## Build and verification policy

- Follow the repository's root and package-specific `AGENTS.md` instructions.
- Keep Rust formatting and lint policy consistent with the existing Rust workspaces.
- Build from each workspace's documented working directory.
- Run the existing TypeScript server and Rust server against the same synthetic compatibility fixtures.
- Do not claim performance gains without reproducible measurements against the same workloads.
- Do not claim the backend is fully ported until every public endpoint, event, persistence path, and agent/tool lifecycle has Rust parity.

## Current status

- Added the isolated Rust service shell at `packages/server-rs` with Tokio/Axum, structured tracing, graceful shutdown, `/health`, and `/meta`.
- Added a read-only SQLite adapter for the current `session_v2` table. It opens an explicitly configured database with SQLite's read-only flag and performs session-list queries without creating, migrating, or writing to the database.
- Added an experimental `GET /__rust/session` endpoint backed by the current `session_v2` table. It supports project, directory, subpath, parent, archive, title-search, order, and limit filters.
- Added base64url JSON cursor encoding and anchor-based previous/next pagination, preserving the originating page filters.
- Normalized the internal CWD metadata envelope and legacy revert-file field while mapping stored rows to the public session-info shape.
- The endpoint remains namespaced rather than replacing `/api/session`. Error envelopes, all schema validation, and full compatibility have not yet been proven by fixtures.
- The implementation has been committed to `rust-native-work`, but it has **not** been compiled or run. The environment used for this work has no Rust toolchain and cannot reach GitHub from its shell, so compilation and runtime verification remain outstanding.
- The TypeScript server remains authoritative; no desktop or CLI client has been redirected.

Next: compile and run the Rust workspace in a Rust-enabled environment, then compare Rust and TypeScript session-list responses and cursor behavior against synthetic database fixtures before exposing any production route.
