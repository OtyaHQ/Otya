# Otya Platform Contracts v1

**Status:** implemented shared Rust contract library; adoption by external product services is a separate integration task.

The Otya platform needs one vocabulary for trusted service context, capabilities, events, audit records and safe error responses. The `otya-engine-contracts` crate provides these product-neutral data contracts. The Engine SDK, module registry and supervisor now consume the same `CapabilityId` type and validation rules.

This contract layer defines data shape and validation. It is not an authentication server, policy engine, message broker, audit database, secrets vault or proof that a serialized context is trusted.

## Scope and ownership

The shared contracts belong to the Otya Engine platform repository. Product repositories can consume released/versioned equivalents through a stable API or SDK once a release channel is approved. Until then, the shared crate is an internal workspace contract.

OEnd, OID, OPoint, O, Omy Play, OWeb and other products retain their own record ownership and authorization rules. The common types help those systems communicate; they do not move financial ledgers, identity records, owner memory or media data into the Engine.

## Version families

| Contract | Version | Purpose |
|---|---:|---|
| Platform contract family | 1 | Major compatibility family |
| Execution context | 1 | Trusted service-to-service caller metadata |
| Event envelope | 1 | Correlated, idempotent event transport payload |
| Audit record | 1 | Product-neutral description of an auditable action |
| Service error | 1 | Consistent caller-safe error response |
| Application API | 2 | Existing in-process application SDK; it has its own lifecycle |

A family version is explicit in serialized records. A receiver must reject unsupported versions rather than guessing or silently treating unknown fields as safe. Breaking changes require a new major contract family or an explicitly versioned new schema.

## Shared identifiers and capabilities

The crate defines validated newtypes for installation, project, component, principal, correlation, event and resource identifiers, plus capability IDs and idempotency keys.

Capability IDs use lowercase dotted names, for example:

- `opoint.inventory.read`
- `opoint.sales.create`
- `owner.approvals.review`
- `omy.metadata.read`

The identifier only names a permission. It does not grant that permission. Grants are computed by a trusted host for a specific installation, project, component and environment. Missing capabilities are denied.

The application SDK, module registry and supervisor now use the shared capability parser. Product-specific authorization still decides whether a person or service may receive a grant.

## Execution context

`ExecutionContext` carries the verified context a trusted host has already established: installation, project, calling component, receiving audience, actor, correlation ID and exact capability grants.

Example:

```rust
use otya_engine_contracts::{
    Actor, CapabilityId, ComponentId, ExecutionContext,
};

let context = ExecutionContext::new(
    "install-001",
    "opoint",
    "org.otya.end",
    "org.otya.opoint",
    Actor::service("org.otya.end").unwrap(),
    "request-001",
    ["opoint.inventory.read", "opoint.sales.create"],
)?;

let audience = ComponentId::new("org.otya.opoint")?;
let required = [CapabilityId::new("opoint.inventory.read")?];
context.validate_for(&audience, &required)?;
```

**Trust boundary:** a serialized execution context is metadata, not a credential. A public browser or mobile client must never be allowed to submit its own installation, project, actor, audience or capabilities and have them accepted as trusted. A receiving service must authenticate the transport, validate the caller against its own identity/policy authority, resolve the intended audience, and construct or verify a fresh context. This crate does not verify JWTs, signatures, sessions, OID membership or service credentials.

## Event envelope

`EventEnvelope` standardizes event ID/type, producer, occurrence time, correlation/causation, optional idempotency key and JSON payload.

Example event names include `opoint.sale.completed`, `oid.account.email_verified`, `omy.release.published` and `o.backup.restore_verified`. These are naming examples, not evidence that each event is currently emitted.

Rules:
- Events identify the product/component that owns the event.
- The event producer remains the authority for the event's meaning and source record.
- Consumers deduplicate by event ID or scoped idempotency key and must tolerate at-least-once delivery.
- Consumers must not infer a financial settlement from a notification or an unverified event.
- Payloads are bounded to 256 KiB in this first contract and must not include passwords, access tokens, API keys, payment PINs or private signing material.
- PII and sensitive business fields require an explicit product-specific data classification and minimum-necessary payload.

The envelope itself does not provide network transport or webhook delivery. The Engine now implements a storage-backed outbox in `otya-engine-events` that persists the envelope and its delivery indexes, supports idempotency/leases/retries/dead-letter redrive, and allows `publish_in` to share the producer's storage transaction. It provides at-least-once queue semantics; the transport, authenticated subscriber adapters and delivery worker lifecycle remain host responsibilities. See [Otya Durable Event Outbox](OTYA_DURABLE_EVENT_OUTBOX.md).

## Audit record

`AuditRecord` identifies an actor, action, target resource, outcome, timestamp and correlation ID. Resource IDs are references only; the product owning the record controls its contents and audit retention.

Use it to make cross-service operations traceable without copying full business rows or secret values into the Engine. A product may add its own more detailed, domain-specific audit history while maintaining the shared correlation and actor vocabulary.

## Service errors

`ServiceError` provides a versioned code, bounded safe message, retryability hint and correlation ID. It must not carry provider raw payloads, stack traces, secret values or authentication details. A `retryable` flag is guidance, not permission to repeat a non-idempotent action; callers must use idempotency and reconcile uncertain provider outcomes.

## Adoption order

1. Use shared `CapabilityId` in new Engine SDK, module and supervisor code. This is already integrated.
2. Connect an authenticated delivery worker and subscriber transport to the durable outbox.
3. Add an isolated OEnd staging canary for one non-financial event, using event ID, correlation and idempotency end to end without routing production traffic.
4. Add common audit references for one staging action while OPoint continues to own its ledger and audit authority.
5. Add OID/service context only after the current deployed authentication and membership checks are mapped to the contract.
6. Publish an external SDK/API version only after compatibility tests, security review and consumer migration evidence exist.

Every rollout is additive: contract mismatch fails closed, product databases stay separate, and rollback restores the previous adapter path without changing authoritative records.

## Tests and acceptance

The shared contract crate tests identifier validation, serde validation, capability deduplication, execution-context audience/grant checks, bounded event payloads, event round-trips, audit validation and safe error messages. The durable event outbox has separate tests for idempotency, exact scope isolation, leases, retries, dead-letter redrive, atomic producer writes, SQLite reopen and rollback. Workspace CI also tests the SDK, module registry and supervisor against the shared capability type.

A contract is ready for cross-product adoption only after:
- producers and consumers agree on a version;
- authenticated transport and actor verification are defined;
- idempotency and retry semantics are tested;
- payload classification and retention are assigned;
- incompatible versions fail closed;
- staged consumer tests demonstrate no cross-product data or privilege leakage.
