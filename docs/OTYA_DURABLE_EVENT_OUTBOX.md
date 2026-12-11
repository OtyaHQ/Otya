# Otya Durable Event Outbox

**Status:** implemented in the Engine workspace and validated by workspace CI, including SQLite persistence and atomic rollback tests. No external product service or network broker is connected yet.

The `otya-engine-events` crate gives Otya applications a durable, installation-local way to record and dispatch events. It uses the existing Engine `Storage` abstraction; it does not introduce a second database.

## What it does

- Stores a versioned `EventEnvelope` and its ready/idempotency indexes atomically.
- Partitions events by installation, optional project and environment (development, staging or production).
- Deduplicates producer retries using the event ID and optional scoped idempotency key.
- Claims due events with worker leases. Only a digest of the lease token is persisted.
- Acknowledges delivered events, schedules retries and recovers expired leases.
- Moves events to a dead-letter state after the configured attempt budget is exhausted.
- Allows a trusted operator to explicitly redrive a dead-letter event.
- Supports writing an event inside the same `StorageTransaction` as the producer's business record.

Delivery is **at-least-once**, not exactly-once. A consumer must commit its own work idempotently and deduplicate by event ID or idempotency key. A lost acknowledgement can result in redelivery.

## Producer API

For a standalone event, use `publish`:

```rust
use otya_engine_contracts::{EventEnvelope, ProjectEnvironment};
use otya_engine_events::EventOutbox;

let outbox = EventOutbox::new(&storage);
let event = EventEnvelope::new(
    "evt-sale-001",
    "install-001",
    Some("opoint".to_owned()),
    ProjectEnvironment::Production,
    "opoint.sale.completed",
    "org.otya.opoint",
    clock.now_ms(),
    "request-001",
    None,
    Some("sale-001-completed".to_owned()),
    serde_json::json!({"sale_id":"sale-001"}),
)?;

let outcome = outbox.publish(event, clock.now_ms(), 8)?;
```

For a business change that must never commit without its event, use `publish_in` with the same transaction:

```rust
let mut transaction = storage.begin()?;
transaction.put("opoint.sales", b"sale-001", encoded_sale)?;

EventOutbox::publish_in(
    &mut *transaction,
    event,
    clock.now_ms(),
    8,
)?;

transaction.commit()?;
```

If any write fails or the transaction is dropped, both the business record and event roll back. The SQLite integration tests cover successful persistence after database reopen and rollback of both writes together.

The event producer owns the event meaning and source record. Keep payloads minimum-necessary; do not include passwords, access tokens, API keys, payment PINs or signing material.

## Delivery worker API

A trusted host runs its own event loop and obtains lease tokens from a cryptographically secure random source. Tokens must be 32–128 URL-safe ASCII characters; the outbox stores only a SHA-256 digest.

```rust
let scope = EventScope::new(
    "install-001",
    Some("opoint".to_owned()),
    ProjectEnvironment::Production,
)?;

let lease_token = secure_random_lease_token();
if let Some(event) = outbox.claim_next(
    &scope,
    "worker-a",
    &lease_token,
    clock.now_ms(),
    30_000,
)? {
    match deliver_to_authorized_consumer(event.envelope()).await {
        Ok(()) => {
            outbox.acknowledge(
                &scope,
                &event.envelope().id,
                "worker-a",
                &lease_token,
                clock.now_ms(),
            )?;
        }
        Err(error) => {
            outbox.retry(
                &scope,
                event.envelope().id(),
                "worker-a",
                lease_token,
                clock.now_ms(),
                clock.now_ms() + retry_delay_ms,
                safe_error_message(&error),
            )?;
        }
    }
}
```

The transport functions above are host responsibilities, not built-in APIs in this crate. A receiving service must authenticate the transport, verify the producer and environment, authorize the event type and construct trusted execution context before acting.

A lease lasts 1 second to 24 hours. A worker must acknowledge or retry before expiry. If it crashes, the next claim recovers the expired lease. Exhausted work becomes `DeadLetter`; it is not retried indefinitely.

An operator may use `redrive` to return a dead-letter event to `Pending`. This resets its attempt counter and clears the last error. Redrive must be an explicitly authorized operational action, with the product's audit policy applied by the host.

## Isolation and authority

The internal storage partition includes:

- installation ID;
- project ID, or an installation-level scope when no project is specified;
- environment.

A worker claims events only from the exact scope supplied to `claim_next`. Staging events are not visible in the production queue. Storage remains local to the operator's Otya installation.

The outbox is not an authorization engine. It does not decide whether OEnd may publish an OPoint event, whether a person can see an event, or whether an event may trigger a refund. Trusted product/host policy must authorize producer and consumer operations separately.

The outbox also does not own business state. OPoint retains its ledger and transaction authority, OID retains its identity authority, O owns owner-only data, and Omy retains local/private media state.

## Current boundaries

Implemented:
- durable storage-backed records and indexes;
- event-ID and idempotency-key conflict checks;
- environment/project/installation partitioning;
- leased claiming, expiry recovery and retry scheduling;
- dead-letter and explicit redrive;
- same-transaction producer writes;
- in-memory behavior tests and SQLite persistence/rollback tests.

Not yet implemented:
- network transport, webhook sender or event broker;
- a continuously running worker process/service lifecycle;
- authentication and authorization adapters for OEnd/OID/OPoint;
- subscriber registry, filtering policy or schema registry;
- retention, compaction, archival or operator dashboard;
- tracing/metrics/alerting integration and delivery SLOs;
- public stable ABI or external SDK release.

The crate is an Engine primitive, not a production-ready cross-product message bus by itself. The next integration is an isolated OEnd staging canary for one non-financial event. It must prove authenticated delivery, replay/idempotency, retry and rollback without changing production routes or product databases.
