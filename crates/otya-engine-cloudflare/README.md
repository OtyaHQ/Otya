# Otya Engine Cloudflare adapter

Experimental Cloudflare provider adapter. The first operation is deliberately read-only.

## Current operation

`otya cloudflare verify-token`:
- reads the token using hidden terminal input;
- calls Cloudflare's token verification endpoint;
- reports token identifier, status and optional expiry;
- does not persist the token;
- redacts the token in Debug output and zeroizes the local wrapper buffer when dropped;
- does not list accounts/resources, check resource-specific scopes, write secrets or create/update/delete resources.

Cloudflare token status does not prove that the token can operate on the account or resources needed by a particular manifest.

## Security boundary

This crate must stay separate from `otya-engine-core`. Provider networking belongs in adapters. The core remains local and provider-neutral.

Do not put tokens in manifests, config files, command-line arguments, environment variables, browser code or logs. This milestone prompts interactively; a protected OS credential-store/OAuth flow remains future work.

## Next steps

1. Account identity discovery with explicit account selection.
2. Read-only resource inventory.
3. Manifest-to-operation scope mapping and minimum-permission checks.
4. Plan generation using live inventory.
5. Credential storage and rotation through the OS credential store.
6. One approved resource mutation in a disposable test account, with idempotency, audit and recovery.
