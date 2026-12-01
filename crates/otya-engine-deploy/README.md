# Otya Engine deployment and distribution contracts

This crate contains two distinct versioned contracts. They must not be conflated.

## Product distribution: `otya.distribution/v1`

A distribution describes an installable product such as Opoint, OWeb or a third-party application. It records:
- distribution identity, semantic version and Engine API compatibility;
- package filename and SHA-256 digest metadata;
- signing key/signature metadata and SBOM/build-provenance references;
- host/runtime/architecture targets with explicit planned, experimental or validated status;
- product components and dependencies on other product APIs;
- required capabilities, database engines/versions and external provider capabilities;
- public configuration keys and secret reference names only;
- trusted lifecycle hook identifiers for install/health/upgrade/migration/recovery checks.

Unknown fields are rejected. Shell commands, secret values and private credentials are not accepted as lifecycle or secret-reference data.

The `distribution check` command parses and validates metadata only. It does **not** verify an Ed25519 signature cryptographically, download an artifact, install software, create infrastructure, create a database or run migrations. A trusted package verifier/keyring and a customer-approved installation planner are later milestones.

The checked-in Opoint and OWeb manifests are schema fixtures, not signed releases. Their digest and signature fields are intentionally illustrative and must never be used as real package trust evidence.

## Provider deployment: `otya.deployment/v1`

The separate experimental deployment manifest declares provider-specific resources, currently for the read-only Cloudflare inventory and non-destructive planning slice.

The planner compares a manifest with an explicit inventory snapshot and emits create, keep or conflict. It never emits deletes, and every plan keeps `apply_enabled = false`. Missing or incomplete inventory coverage is a conflict, not evidence that a resource is absent.

## Commands

```sh
cargo run -p otya-engine-cli -- distribution check --file examples/distributions/opoint.otya.dist.toml
cargo run -p otya-engine-cli -- distribution check --file examples/distributions/oweb.otya.dist.toml
cargo run -p otya-engine-cli -- manifest check --file examples/deployments/opoint.otya.toml
cargo run -p otya-engine-cli -- deploy plan --manifest examples/deployments/opoint.otya.toml --inventory examples/deployments/opoint-inventory.example.json
```

## Data ownership

A product declares compatible data adapters; it does not silently select a vendor or create a vendor account. The operator chooses a supported database and owns its account, costs, credentials, backups and records. OWeb consumes Opoint API endpoints and declares no direct Opoint database connection.

Opoint currently declares PostgreSQL and Cloudflare D1 as candidate primary-database adapters in its example contract. This is a product target declaration, not proof that both customer-owned adapter implementations are complete. Firestore is not listed as a drop-in Opoint database: a document database requires its own reviewed schema and financial transaction model.

## Current safety boundary

No product installer or package signature verifier is implemented here. No infrastructure mutations, secret injection, customer database migrations, backups or rollbacks are performed. This crate is not yet a production installation tool.
