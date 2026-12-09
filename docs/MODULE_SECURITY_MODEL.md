# Otya Module Security Model

## Declaration and approval are separate

An operation module supplies a manifest containing its reverse-DNS ID, version, module API version and exact operation kinds. Each operation may list required capability identifiers. These values describe what the module asks to do; they never grant permission.

The trusted local host supplies a separate operator approval for the exact module ID. It contains an enabled/disabled decision and capabilities approved by the operator. On Linux, these decisions persist per installation in the owner-controlled `modules.toml` file under the installation's private configuration directory. The file uses schema version 1 and mode 0600; updates are written to a private temporary file and atomically published. A missing policy file means every module is disabled.

## Registration and execution

The `otya-engine-modules` crate validates identifiers, API versions and operation declarations; rejects duplicate module IDs and operation kinds; restricts handler binding to kinds in the static manifest; requires every declared operation to have a handler; and installs approved handlers atomically.

Each module receives a distinct queue scope (`module.<module-id>`). An operation is eligible only when the module is enabled and every capability it declares has been approved. A module that requests `mail.send` but is approved only for `mail.read` cannot execute its send operation.

## Publisher and package trust

The experimental `otya-engine-module-package` crate verifies Ed25519 publisher signatures over a deterministic canonical manifest. The signed manifest binds the module ID, version, release sequence, API version, operation declarations, requested capabilities and executable SHA-256 digest. The verifier requires an explicitly trusted publisher key, rejects revoked or unknown publishers, hashes the executable as a bounded stream and rejects content that does not match the signed digest.

An installation-ledger data model rejects a lower release sequence and rejects a different package that attempts to reuse an installed sequence. The Linux CLI separately persists per-installation publisher keys and revocation flags in owner-only `publishers.toml`, with `otya publishers list`, `trust` and `revoke` commands and atomic replacement. These local records are not yet consumed automatically by a package-install command, and the accepted-release ledger remains in-memory only; both integrations are required before package installation is available. Publisher trust is separate from operator approval: a valid signature authenticates package origin and integrity, but does not enable a module or grant a capability.

## Trust boundary

The module implementation is executable code. This first version registers statically linked Rust implementations trusted as part of the installed host binary. A manifest is not executable code and cannot authorize itself. The CLI currently compiles only the first-party local health module.

The registry is an authorization and registration boundary, not a same-process sandbox. An untrusted native library or script must not be loaded into the engine process and treated as safe because it has a manifest or signature. Third-party dynamic modules require a separate process boundary, authenticated host protocol, protected package installation, resource limits and a reviewed platform sandbox before they can run.

Operator approvals must come from owner-controlled local configuration or an authenticated operator action. They must not be derived from application request bodies, module package metadata or unverified identity headers. The modules enable command changes only the enabled flag; it grants no new capabilities. The modules grant command accepts only a capability declared by a module compiled into this build, and modules revoke removes that grant. Disabling preserves the recorded grants but makes them inactive. Disable and revoke also request graceful shutdown of the local worker; because shutdown is cooperative, an in-flight handler must reach its next checkpoint before the process exits. The worker checks the persisted approval before queuing or executing its health operation on startup.

## Current scope and future work

Implemented: typed manifests, independent host approval, persistent per-installation approvals, modules list/enable/disable/grant/revoke, private atomic policy updates, exact handler binding, per-module scopes, capability intersection, duplicate detection, atomic supervisor attachment and regression tests.

Implemented as experimental foundations: bounded versioned IPC framing, HMAC launch challenge bound to module ID and manifest digest, one-in-flight request correlation and protocol validation in `otya-engine-module-protocol`; signed canonical module manifests, Ed25519 publisher verification, executable digest checking, publisher-key revocation and a rollback-ledger data model in `otya-engine-module-package`.

Not yet implemented: documented publisher-root provisioning/key rotation and integration of the persisted trust file into a package installer; durable persistence of package rollback records; signed archive distribution, safe unpacking and installation; protected secret-descriptor handoff; third-party process launch; OS sandboxing; process/resource limits; enforced deadlines; versioned module installation/upgrades; WASI sandboxing; per-module resource budgets; dynamic third-party loading or module management APIs/Console UI.

See [Module Process Boundary](MODULE_PROCESS_BOUNDARY.md), [Module Operations](MODULE_OPERATIONS.md), [Local Supervisor](LOCAL_SUPERVISOR.md) and [Applications on Otya](APPLICATIONS_ON_OTYA.md).
