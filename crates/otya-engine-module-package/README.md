# Otya module package verification

This experimental crate verifies a signed module manifest against an explicit
publisher trust store and hashes the executable stream before treating a
package as verified.

## What it provides

- Deterministic, domain-separated canonical manifest encoding.
- Ed25519 publisher signatures using the maintained `ed25519-dalek` crate.
- Publisher key identifiers derived from public-key bytes.
- Explicit trusted-key import, duplicate prevention and revocation.
- A 512 MiB bounded streaming executable digest check.
- Per-module monotonic release sequence checks and an install-ledger data model.

## What it does not provide

It does not fetch or unpack archives, install files, persist the trust store or
ledger, launch a process, create a protected secret descriptor, apply Linux
sandboxing, or enforce CPU/memory/network/filesystem limits. The caller must
verify the executable bytes from the exact protected path it will later launch,
avoid time-of-check/time-of-use path substitution, persist the trust store and
ledger securely, and only launch after the OS isolation boundary is active.

Third-party module execution remains disabled. A valid publisher signature is
not operator approval and does not grant module capabilities.

See [Module Process Boundary](../../docs/MODULE_PROCESS_BOUNDARY.md) and
[Module Security Model](../../docs/MODULE_SECURITY_MODEL.md).
