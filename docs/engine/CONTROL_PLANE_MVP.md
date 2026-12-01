# Otya Engine Control-Plane MVP

**Status:** first source-code foundation added; CI verification pending.  
**Scope:** local manifest validation, desired-state preview and read-only Cloudflare token verification.

## What exists in this milestone

- Rust workspace with `otya-core` and the `otya` CLI.
- Versioned TOML manifest schema (schema version 1), with each resource binding and secret reference explicitly attached to a named Worker.
- Strict manifest validation for application IDs, resource names, relative paths, duplicate resources/bindings and secret references.
- Secret references contain names only. Unknown fields such as secret values are rejected.
- Provider-neutral read-only inventory trait.
- Deterministic desired-state plan preview. The plan explicitly says that live inventory is still required and apply is disabled.
- Cloudflare API token verification through the documented `GET /user/tokens/verify` endpoint.
- Token input is hidden in the terminal, is not persisted, is redacted in Debug output and is zeroized on drop.
- Rust CI for formatting, tests and Clippy.

## Commands in this milestone

```text
otya manifest validate examples/customer-opoint/otya.toml
otya plan examples/customer-opoint/otya.toml
otya cloudflare verify-token
otya doctor
```

The Cloudflare token check confirms only whether Cloudflare reports a token as active. It does not prove the token contains the permissions required by a deployment. The current connector is read-only and creates no Cloudflare resources.

## Explicitly not implemented yet

- Cloudflare OAuth flow or persistent secure credential storage.
- Cloudflare account selection and inventory.
- Per-resource permission/scope preflight.
- Provisioning/apply, deletion, domain/DNS changes or secret writes.
- Signed application artifact download or verification.
- D1 migration application, backup or rollback.
- Desktop application.
- Opoint standalone build/profile and local customer identity.
- OWeb application source and deployment.
- Production release or customer-account validation.

## Next implementation gates

1. Add account discovery and typed Cloudflare inventory using the selected account.
2. Map each manifest resource to required scopes and account capabilities; check plan/availability.
3. Generate a reviewed plan from observed and desired resource state.
4. Add secure local credential persistence and revocation.
5. Implement one resource type end to end in a disposable test account, behind explicit approval.
6. Add signed artifact deployment, migration preflight and rollback before expanding resource coverage.

No production Cloudflare account has been contacted by the repository changes in this milestone.
