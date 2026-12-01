# Otya Engine Customer Deployment Control-Plane MVP

**Status:** experimental source added in [PR #14](https://github.com/OtyaHQ/Otya/pull/14), stacked on the installable Engine workspace. Rust CI and review are pending.  
**Purpose:** establish the first manifest, local inventory-planning and read-only Cloudflare authentication-check interfaces without modifying customer infrastructure.

## Source location

The implementation is being added to the existing Rust Engine workspace, not a second Cargo workspace:

- `crates/otya-engine-deploy`: versioned customer deployment manifests and non-destructive local planning.
- `crates/otya-engine-cloudflare`: isolated Cloudflare provider adapter.
- `crates/otya-engine-cli`: user-facing commands backed by the same Engine workspace.
- `examples/deployments/`: Opoint customer-owned resource-contract example, proposed OWeb resource-contract example and sample inventory.

PR #14 is draft. The code has not yet passed its new CI run and is not a released installer.

## Commands added for the MVP

```text
otya manifest check --file examples/deployments/opoint.otya.toml
otya deploy plan --manifest examples/deployments/opoint.otya.toml --inventory examples/deployments/opoint-inventory.example.json
otya cloudflare verify-token
```

The deployment manifest is an experimental `otya.deployment/v1` TOML format. It describes application/version, deployment profile/environment, desired Cloudflare resource types/names, Worker bindings and secret references. Secret values and customer account IDs do not belong in the manifest.

## Safety boundaries

- The planner requires an explicit inventory snapshot with schema, provider, account reference and environment.
- The planner reports create/keep/conflict and never emits a delete action.
- Ambiguous matches and matches without provider resource IDs are conflicts.
- Every generated plan sets `apply_enabled = false`. A conflict-free preview is not approval or permission to deploy.
- The Cloudflare command prompts for a token with terminal input hidden and checks token status only. It does not persist the token or check account/resource scopes.
- No Cloudflare resources, secrets, routes, domains or databases are created or changed by this MVP.

## Not implemented

- Cloudflare OAuth and account selection.
- Account/resource inventory and scope/permission preflight.
- Protected credential persistence and revocation.
- Provisioning/apply, Worker deployment, bindings or secret injection.
- Database migration execution, backup, rollback or recovery.
- Signed artifact distribution.
- Desktop application and customer-hosted management UI.
- Opoint standalone identity/profile migration.
- OWeb application source and deployment.

## Acceptance gates

1. Rust formatting, Clippy, all workspace tests, release build and minimum-supported Rust CI pass for PR #14.
2. Opoint and proposed OWeb sample manifests validate; inventory tests prove account/environment mismatch and resource ambiguity fail closed.
3. Add Cloudflare account identity/resource inventory without persisting credentials in manifests, logs or browser code.
4. Add per-resource minimum-scope preflight and plan approval metadata.
5. Only then propose one resource mutation in a disposable test Cloudflare account, with idempotency, audit, rollback and customer approval.

The current source is a foundation, not a production deployment system. No production Cloudflare account was used for this change.
