# ADR-001: Codex stays host-native

## Status

Accepted; reviewed 2026-08-13.

## Context

Vellum must preserve the Codex workspace, shell, sandbox, approvals,
thread identity, and native app-server semantics. Containerizing Codex would
change those host-owned contracts and create a second session authority.

## Decision

Codex runs as the host-native Codex app-server and remains the sole
authority for threads, turns, approvals, workspaces, and sessions.

## Consequences

- The model proxy may be isolated without containerizing Codex.
- Vellum must not synthesize a second durable session store.
- Resume validation uses the native thread ID.
