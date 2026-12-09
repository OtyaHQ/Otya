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

The handler API remains synchronous and does not require Tokio or another async runtime. For long-running loops, handlers receive a `HandlerControl` and must call `checkpoint()` regularly. A checkpoint renews the lease when its heartbeat window is due (approximately every third of the configured lease duration) and reports whether shutdown was requested. Handlers may also call `heartbeat()` explicitly. A handler that does not checkpoint can still lose its lease; completion after expiry is rejected.

`WorkerRunner` provides a bounded batch using standard-library scoped threads. Its configured concurrency is limited to 1-64 (default 1); each supplied `WorkerLease` represents one invocation and must contain a unique worker ID and fresh lease token. A batch processes at most one operation per slot. The host owns the outer scheduling loop and must generate new lease tokens for each batch. This avoids a mandatory async runtime and gives operators an explicit concurrency ceiling.

The host obtains a cloneable `ShutdownHandle`. Requesting shutdown prevents later batches and newly-started slots from claiming work. In-flight handlers see the request at their next checkpoint and should finish safely or return a retryable failure so the journal re-queues the operation. The runner never forcibly terminates a handler thread: handlers that block without checkpoints can delay graceful shutdown. This is intentional because forcibly killing arbitrary application code is unsafe.

These facilities are still experimental. Before a stable release that supports persisted operation data, any upgrade path for stores created by earlier experimental builds must backfill the per-kind ready index.

A process can stop after an external system accepts an action but before the operation journal records success. This supervisor therefore does not promise exactly-once external side effects. Handlers must use downstream idempotency and reconciliation where supported.

## Worker batches and shutdown

The host creates a runner with `WorkerRunnerConfig::new(max_concurrency)`, obtains a `ShutdownHandle`, and calls `run_batch` with up to that many `WorkerLease` entries. The runner launches at most the configured number of scoped OS threads and returns one `WorkerResult` per started slot. Duplicate worker IDs and duplicate lease tokens are rejected.

A batch is deliberately finite: each slot claims at most one operation. A host may call another batch while shutdown has not been requested, but it must provide fresh lease tokens for the next invocations. There is no internal infinite loop, scheduler, network listener or required async runtime. The Linux CLI attaches handlers through `otya-engine-modules`. Modules declare operation kinds and required capabilities, while operator approval is supplied independently. Grants are module-scoped and filter out every operation whose full capability set is not approved. The first-party health module is the only module compiled into the CLI; operator approval is persisted in the installation's private modules.toml file and defaults to disabled. The modules list/enable/disable/grant/revoke commands manage this local policy. The worker refuses health operations until the operator explicitly enables the module. This trusted-code registry does not sandbox dynamic third-party code.

Call `ShutdownHandle::request_shutdown()` from the host's signal/termination path. Existing handlers should observe `HandlerControl::checkpoint()`, complete cleanup and return a retryable failure when work should be resumed by another worker. The runner joins its in-flight threads before returning; it does not kill them.

## CLI integration

On Linux, the command `otya worker self-check` exercises the real journal-to-handler path once. It requires an existing file-backed SQLite configuration and database, writes one local health-check operation to the durable journal, constructs a fixed host-owned grant for only `engine.health_check` in the `engine.local` scope, creates a fresh 32-byte OS-random lease token, and executes one bounded batch. The built-in handler performs a SQLite health check and returns a persisted result. The command does not expose grant construction to application input or register arbitrary application handlers. It is a diagnostic integration, not a general-purpose application worker service.

## Not included

The CLI can run a long-lived foreground worker process, but does not daemonize, install or enable OS service units, expose a listener, authenticate network callers, resolve provider secrets, deploy resources, call external APIs or perform financial/payment actions. The optional batch runner creates only the explicitly bounded standard-library worker threads described above. It provides the local dispatch and permission-checking layer that a separately reviewed host runtime can later own.

It does not merge projects or share data across operator installations. Each installation has its own storage, handler registry, keys and grants.
