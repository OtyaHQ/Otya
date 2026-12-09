# Otya Module Security Model

## Declaration and approval are separate

An operation module supplies a static manifest containing its reverse-DNS ID, version, module API version and exact operation kinds. Each operation may list required capability identifiers. These values describe what the module asks to do; they never grant permission.

The trusted local host supplies a separate operator approval for the exact module ID. It contains an enabled/disabled decision and capabilities approved by the operator. The registry rejects approvals for a different module and rejects capabilities that the module did not request. On Linux, these decisions persist per installation in the owner-controlled modules.toml file under the installation's private configuration directory. The file uses schema version 1 and mode 0600; updates are written to a private temporary file and atomically published. A missing policy file means every module is disabled.

## Registration and execution

The otya-engine-modules crate validates identifiers, API versions and operation declarations; rejects duplicate module IDs and operation kinds; restricts handler binding to kinds in the static manifest; requires every declared operation to have a handler; and installs approved handlers atomically.

Each module receives a distinct queue scope (module.<module-id>). An operation is eligible only when the module is enabled and every capability it declares has been approved. A module that requests mail.send but is approved only for mail.read cannot execute its send operation.

## Trust boundary

The module implementation is executable code. This first version registers statically linked Rust implementations that are trusted as part of the installed host binary. A manifest is not executable code and cannot authorize itself. The CLI currently compiles only the first-party local health module.

The registry is an authorization and registration boundary, not a same-process sandbox. An untrusted native library or script must not be loaded into the engine process and treated as safe because it has a manifest. Third-party dynamic modules require a separate process boundary, authenticated host protocol, resource limits and a reviewed platform sandbox before they can run.

Operator approvals must come from owner-controlled local configuration or an authenticated operator action. They must not be derived from application request bodies, module package metadata or unverified identity headers. The modules enable command changes only the enabled flag; it grants no new capabilities. The modules grant command accepts only a capability declared by a module compiled into this build, and modules revoke removes that grant. Disabling preserves the recorded grants but makes them inactive. Disable and revoke also request graceful shutdown of the local worker; because shutdown is cooperative, an in-flight handler must reach its next checkpoint before the process exits. The worker checks the persisted approval before queuing or executing its health operation on startup.

## Current scope and future work

Implemented: typed manifests, independent host approval, persistent per-installation approvals, modules list/enable/disable/grant/revoke, private atomic policy updates, exact handler binding, per-module scopes, capability intersection, duplicate detection, atomic supervisor attachment and regression tests.

Implemented as an experimental foundation: bounded versioned IPC framing, HMAC launch challenge bound to module ID and manifest digest, one-in-flight request correlation and protocol validation in otya-engine-module-protocol. This is not yet connected to a process launcher.

Not yet implemented: signed package verification, protected secret-descriptor handoff, third-party process launch, OS sandboxing, process/resource limits, enforced deadlines, versioned module installation/upgrades, WASI sandboxing, per-module resource budgets, dynamic third-party loading or module management APIs/Console UI.

See [Module Process Boundary](MODULE_PROCESS_BOUNDARY.md), [Module Operations](MODULE_OPERATIONS.md), [Local Supervisor](LOCAL_SUPERVISOR.md) and [Applications on Otya](APPLICATIONS_ON_OTYA.md).
