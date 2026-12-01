# Otya Engine distribution and deployment descriptors

Experimental crate for strict Otya product distribution descriptors and provider-specific deployment manifests.

## Product distribution descriptor

The new `otya.distribution/v1` schema describes a versioned product package independently of where it is installed. It records:
- distribution identity, kind, version and release channel;
- minimum Engine and Engine API version requirements;
- host targets with an explicit readiness state (planned, prototype, implemented or released);
- versioned components and their implementation status;
- product dependencies and required API compatibility range;
- database engines/version ranges and adapter readiness;
- Engine capability requirements;
- secret reference names and purposes only.

Examples:
```sh
otya distribution check --file examples/distributions/opoint.otya-distribution.toml
otya distribution check --file examples/distributions/oweb.otya-distribution.toml
```

OWeb declares a required dependency on a compatible Opoint API and declares no database of its own. Opoint's example marks Windows/macOS desktop targets as planned; it does not claim a desktop client is already released.

This first descriptor implementation validates syntax and compatibility metadata only. It is not yet a signed package, installer, release channel, cryptographic signature verifier or deployment executor. Do not treat `prototype`/ `planned` capabilities as available for production installation.

## Provider-specific deployment manifest

The current experimental `otya.deployment/v1` schema is a separate Cloudflare resource-planning contract. It declares desired Cloudflare resources, Worker bindings and secret references for the selected deployment profile/environment. It must not be confused with the product distribution descriptor, and D1 in the sample does not make D1 mandatory for Opoint customers.

## Manifest

The current experimental schema is `otya.deployment/v1`. It declares:
- application ID, display name and semantic version;
- provider, deployment profile and environment;
- desired Cloudflare resource types and names;
- Worker-to-resource binding references;
- secret names and descriptions only.

Unknown fields are rejected. Secret values, account tokens, private keys, PINs and OTPs do not belong in a manifest.

## Planning

The planner compares the manifest with an explicit JSON inventory snapshot. It emits create, keep or conflict for each declared resource. Ambiguous matches block a conflict-free plan. The planner never emits delete actions.

An inventory snapshot must identify its schema, provider, account reference and environment. It is not live truth; it may be stale or incomplete.

Every plan has `apply_enabled = false` in this milestone. A conflict-free preview is not customer approval and is not authorization to mutate infrastructure.

## Example

```sh
cargo run -p otya-engine-cli -- manifest check --file examples/deployments/opoint.otya.toml
cargo run -p otya-engine-cli -- deploy plan --manifest examples/deployments/opoint.otya.toml --inventory examples/deployments/opoint-inventory.example.json
```

## Not implemented

- Live Cloudflare account inventory.
- Scope/permission preflight.
- Apply/create/update/delete operations.
- Secret injection.
- Worker deployment or D1 migration.
- Backup, rollback or recovery.

This crate is not a production deployment tool.
