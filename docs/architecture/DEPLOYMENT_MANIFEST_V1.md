# Otya Deployment Manifest v1

**Status:** implemented as an experimental parser and offline planner; not yet a stable format.

## Purpose

An Otya deployment manifest describes the customer-owned infrastructure required by one application release. It is declarative: it describes desired resources and bindings, not credentials or commands to execute.

The first provider is Cloudflare. The schema is versioned and kept separate from .ot source code and from the otya.toml package manifest.

## Example

See:

- examples/deployments/opoint.otya.toml
- examples/deployments/oweb.otya.toml

A manifest contains:

- schema_version: exact deployment schema version.
- application: stable application ID, display name and semantic version.
- deployment: provider and environment.
- resources: desired Workers, D1 databases, R2 buckets, KV namespaces, Queues, Durable Object namespaces and custom domains.
- bindings: symbolic references from Workers to resources declared in the same manifest.
- secrets: names and descriptions of required/optional secrets only.

## Rules

1. Customer Cloudflare account IDs are selected during authorization and do not belong in a reusable application manifest.
2. API tokens, OAuth tokens, passwords, provider credentials, private keys, PINs, OTPs and secret values are forbidden in manifests.
3. Unknown fields are rejected. This makes accidental secret-value fields fail validation rather than being silently ignored.
4. Resource IDs are stable logical identifiers. Provider names are physical resource names.
5. Every binding target must refer to a declared resource ID.
6. Only Workers may declare resource bindings.
7. Repeated logical IDs, duplicate provider resource names of the same kind and repeated Worker binding names are rejected.
8. The planner creates only resources declared by the selected application manifest. It never deletes resources.
9. Existing matching resources are kept and associated with their provider IDs. Ambiguous duplicate matches are conflicts and block a safe plan.
10. Production plans are marked as requiring explicit customer approval.

The required flag means the application must not activate when that resource is unavailable. A resource listed in the manifest is still part of the desired resource graph.

## CLI

From the repository root:

~~~sh
cargo run -p otya-provisioner -- manifest check examples/deployments/opoint.otya.toml

cargo run -p otya-provisioner -- deploy plan \
  --manifest examples/deployments/opoint.otya.toml
~~~

To compare against an inventory snapshot:

~~~sh
cargo run -p otya-provisioner -- deploy plan \
  --manifest examples/deployments/opoint.otya.toml \
  --inventory customer-inventory.json
~~~

Inventory JSON has this shape:

~~~json
{
  "resources": [
    {
      "kind": "d1_database",
      "name": "opoint-primary",
      "external_id": "provider-resource-id"
    }
  ]
}
~~~

The plan command only parses local files and emits JSON. It does not contact Cloudflare or change customer infrastructure.

## Current implementation boundary

Implemented in the initial Rust slice:

- Manifest parsing and strict validation.
- Semantic-version validation.
- Resource and binding validation.
- Secret-name declarations without secret values.
- Local inventory comparison.
- Create/keep/conflict planning.
- Production approval flag.
- No deletion action.

Not yet implemented:

- Cloudflare OAuth and account selection.
- Remote resource inventory.
- Cloudflare resource creation or update.
- Worker and Static Assets deployment.
- Secret injection.
- Database migration execution.
- Apply, rollback, backup and recovery.
- Desktop/web management interfaces.

These omissions are intentional. The plan/apply boundary must be reviewed before live account mutation is introduced.
