# Otya Engine Customer Deployment Control-Plane MVP

**Status:** experimental source in [PR #14](https://github.com/OtyaHQ/Otya/pull/14), stacked on the existing installable Engine workspace. The expanded Cloudflare inventory code still requires a fresh full CI run and review.  
**Purpose:** establish manifest validation, explicit-inventory planning and read-only Cloudflare account/resource inspection without modifying customer infrastructure.

## Source location

The implementation is being added to the existing Rust Engine workspace, not a second Cargo workspace:

- `crates/otya-engine-deploy`: versioned customer deployment manifests, inventory contracts and non-destructive local planning.
- `crates/otya-engine-cloudflare`: isolated Cloudflare provider adapter.
- `crates/otya-engine-cli`: user-facing commands backed by the shared Engine workspace.
- `examples/deployments/`: Opoint customer-owned resource-contract example, proposed OWeb resource-contract example and sample inventory.

PR #14 is a draft implementation review. The code is not a released installer and must not be used to change production resources.

## Commands added for this MVP

~~~text
otya manifest check --file examples/deployments/opoint.otya.toml
otya deploy plan --manifest examples/deployments/opoint.otya.toml --inventory examples/deployments/opoint-inventory.example.json
otya cloudflare verify-token
otya cloudflare accounts
otya cloudflare inventory --account-id ACCOUNT_ID --environment development
~~~

The deployment manifest is an experimental `otya.deployment/v1` TOML format. It describes application/version, deployment profile/environment, desired Cloudflare resource types/names, Worker bindings and secret references. Secret values and customer account IDs do not belong in the manifest.

## Read-only inventory coverage

The Cloudflare adapter independently checks:
- Workers scripts.
- D1 databases.
- R2 buckets.
- KV namespaces.
- Queues.
- Durable Object namespaces.

Custom-domain inventory is explicitly marked unsupported until zone/domain/route discovery is implemented.

Each resource family has a coverage status. A missing permission, unauthorized response, failed list request or unsupported resource family is not represented as an empty complete list. The planner requires complete coverage for each desired resource type before it can classify an absent resource as a creation candidate. Incomplete coverage is a conflict, not a create.

The adapter records the minimum read permission associated with each list operation. It does not broaden scopes automatically. The token is entered using hidden terminal input and is not persisted by these CLI commands.

## Safety boundaries

- Account discovery and resource inspection are read-only.
- The planner requires an explicit inventory snapshot with schema, provider, account reference and environment.
- The planner reports create/keep/conflict and never emits a delete action.
- Ambiguous matches and matches without provider resource IDs are conflicts.
- Missing, denied, failed or unsupported inventory coverage is a conflict.
- Every generated plan sets `apply_enabled = false`. A conflict-free preview is not approval or permission to deploy.
- No Cloudflare resources, secrets, routes, domains or databases are created or changed by this MVP.

## Not implemented

- Cloudflare OAuth and protected local credential storage/rotation/revocation.
- Full per-resource permission preflight and selected-account confirmation UX.
- Provisioning/apply, Worker deployment, binding changes or secret injection.
- Database migration execution, backup, rollback or recovery.
- Signed artifact distribution.
- Desktop application and customer-hosted management UI.
- Opoint standalone identity/profile migration.
- OWeb application source and deployment.

## Acceptance gates

1. Stable Rust format, Clippy, full workspace tests, CLI smoke tests, release build and minimum-supported Rust checks pass on the expanded PR #14 head.
2. Opoint and proposed OWeb sample manifests validate; inventory tests prove account/environment mismatch, incomplete coverage and resource ambiguity fail closed.
3. Add secure local credential storage/OAuth and a complete permission review UX.
4. Generate plans from fresh live inventory and require explicit customer approval.
5. Only then propose one resource mutation in a disposable test Cloudflare account, with idempotency, audit, rollback and customer approval.

The current source is a foundation, not a production deployment system. No production Cloudflare account was used for this source change.
