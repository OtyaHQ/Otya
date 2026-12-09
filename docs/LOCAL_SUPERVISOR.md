# Local operation supervisor

**Status:** experimental Rust component, under review. It is not yet a daemon, network API, Console feature or production service.

## Responsibility

The supervisor connects the durable operation journal to explicitly registered local handlers. It is transport-neutral and uses the existing operator-owned storage contract through the operations crate.

One call to `OperationSupervisor::tick` processes at most one eligible due operation:

1. The trusted host supplies the project scope, worker identity, time and a fresh lease token.
2. The supervisor computes the eligible operation kinds from the intersection of the project grant, explicitly registered handlers and each handler's required capabilities.
3. The queue selects the earliest due operation from those eligible kinds only.
4. The supervisor calls the matching handler with a bounded, immutable operation context.
5. It records the handler result, or stores a sanitized failure and an optional bounded retry time.

A denied kind, missing handler or missing capability is not claimed. The operation remains queued, does not consume an attempt, and remains available to another worker that has the correct handler and grant. The queue maintains kind-specific ready indexes transactionally so unrelated job kinds do not block eligible work.

## Trust boundary

`ExecutionGrant` is a trusted-host object, not an HTTP request schema. The host must authenticate the operator or service principal and authorize the project before constructing the grant. Never build it from client-provided JSON, headers or query parameters.

The caller must provide:
- A trustworthy Unix-epoch millisecond clock through `SupervisorClock`. The supervisor samples it before claiming and samples it again after the handler returns, so completion and retry timestamps are not based on a stale poll-start time.
- A cryptographically secure random lease token (at least 32 URL-safe ASCII characters), unique to this claim.
- A worker identity derived from the authenticated host process.
- A scope grant that allows only the operation kinds and capabilities approved for that project.

Handler registrations are installation-local code configuration. An untrusted application must not be able to register a handler or grant itself a capability.

## Execution and retries

Handlers implement `OperationHandler` and return a JSON value or a typed failure. Required capabilities are attached at registration and included in the eligibility calculation before a claim is made. Retry delays requested by a handler are clamped to the supervisor's configured maximum; the journal enforces each operation's maximum attempt count.

The journal writes a per-kind ready index alongside the ordinary time-ordered ready index. Enqueue, claim, retry, cancellation and expired-lease recovery update these indexes in the same storage transaction. This keeps a restricted worker from repeatedly claiming and discarding unrelated work.

The first API is synchronous and intended for bounded handler calls. A handler that runs longer than its lease can lose the lease; completion after expiry is rejected. Long-running handlers, heartbeat renewal during handler execution, cooperative cancellation, graceful process shutdown, parallel worker pools and a managed service loop are follow-on work. The current queue and supervisor changes remain experimental; before a stable release that supports persisted operation data, any upgrade path for stores created by earlier experimental builds must backfill the new per-kind ready index.

A process can stop after an external system accepts an action but before the operation journal records success. This supervisor therefore does not promise exactly-once external side effects. Handlers must use downstream idempotency and reconciliation where supported.

## Not included

This component does not start a daemon, spawn threads, expose a listener, authenticate network callers, resolve provider secrets, deploy resources, call external APIs or perform financial/payment actions. It provides the local dispatch and permission-checking layer that a separately reviewed host runtime can later own.

It does not merge projects or share data across operator installations. Each installation has its own storage, handler registry, keys and grants.
