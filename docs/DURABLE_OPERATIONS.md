# Durable operations and worker leases

**Status:** experimental Rust library, under review on the Engine development branch. It is not yet exposed through the operator Console or a running supervisor.

## Purpose

Otya services need a common way to record work before executing it. The operations crate supplies that foundation without tying application code to one queue vendor or requiring an Otya-hosted service.

Each operation belongs to a project or module scope inside one operator-owned Engine installation. The journal stores the operation, an idempotency index, and either a due-work index or an active-lease index in the same storage transaction.

## Implemented contract

- Enqueue is atomic and idempotent within a scope. Reusing a key with the same operation kind and payload returns the original record; reusing it for different work is rejected.
- Due work is ordered by its scheduled time. Fixed-width timestamp indexes allow bounded prefix scans without loading every historical operation.
- A worker claims an operation using its identity and an unpredictable lease token supplied by the trusted host.
- Only a SHA-256 digest of the lease token is persisted. Completion, retry and lease renewal must present the matching worker and token.
- Lease expiry is recovered atomically. The operation is re-queued while attempts remain, or moved to Failed when the configured attempt limit is reached.
- Failures can be retried at an explicit timestamp. The caller, not the storage layer, selects the backoff policy.
- Queued work can be cancelled. Running work is not force-stopped; cooperative cancellation is a separate future contract.
- Payload and result JSON are each limited to 256 KiB. Operation error text is limited to 1 KiB.
- A worker lease lasts from one second to 24 hours. A new operation can have at most 32 attempts.
- Each claim/recovery pass scans no more than the storage contract's 10,000-entry limit per index. Timestamp ordering means the earliest due or expired entries are considered first.

## Host responsibilities

The future Engine supervisor must:

1. Supply a trustworthy Unix-epoch millisecond clock.
2. Generate each lease token from a cryptographically secure random source (at least 32 URL-safe ASCII characters); never derive it from an operation ID.
3. Run only handlers that the installation owner has enabled and the project has permission to invoke.
4. Renew leases while work is legitimately running, and stop reporting success after a lease expires.
5. Choose bounded retry times, apply rate limits and record sanitized error messages.
6. Keep raw credentials and payment secrets out of payloads. Payloads should contain secret references or other non-secret input only.

## Not implemented yet

This crate does not start worker processes, run a scheduler loop, authenticate remote callers, execute provider actions, guarantee exactly-once external side effects, provide a dead-letter UI, or replicate a queue across independent Engine installations. External handlers must still use idempotency at their own side-effect boundary: a worker can crash after a provider accepted an action but before the operation is marked Succeeded.

The first adapter is the existing Engine storage contract. SQLite persistence is provided by the separate optional storage crate; the operations layer has no dependency on SQLite itself. The automated tests use an atomic in-memory storage test double, while the existing SQLite adapter has its own transaction and rollback tests.

The persisted idempotency index is intentionally retained. Deletion, archival and key-reuse rules require a separate retention policy before they can be enabled safely.
