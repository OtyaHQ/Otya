# Otya Engine deployment planner

Experimental crate for declarative deployment manifests and local desired-state planning.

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
