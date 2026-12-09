# Otya Module Operations

## What is managed

The Linux CLI currently includes one compiled module: org.otya.engine.health (Otya Local Health). It exposes the local SQLite health-check operation. This is an initial end-to-end module-management path, not a claim that third-party packages can already be installed or loaded.

Each installation stores its operator decisions in:

- Default instance: $XDG_CONFIG_HOME/otya-engine/modules.toml (falling back to ~/.config/otya-engine/modules.toml).
- Named instance: $XDG_CONFIG_HOME/otya-engine/instances/NAME/modules.toml (with the same fallback base directory).

The file is separate from otya-engine.toml, uses policy schema version 1, and is owner-only (0600) inside the private configuration directory (0700). A missing file means no modules are enabled. Policy updates use a private temporary file and atomic rename; unsafe existing targets such as symlinks or non-regular files are rejected. The file must not contain API keys or other secrets.

## Operator commands

List what is compiled into this build and what the installation has approved:

```sh
otya modules list
```

Enable the first-party health module. Enabling changes only the enabled flag; it grants no capabilities:

```sh
otya modules enable org.otya.engine.health
```

Disable it without erasing saved capability decisions:

```sh
otya modules disable org.otya.engine.health
```

For future compiled modules that request capabilities, grant or revoke only a capability named in that module's manifest:

```sh
otya modules grant MODULE_ID --capability mail.send
otya modules revoke MODULE_ID --capability mail.send
```

Add --instance NAME to each command to operate on a separate local installation. Add --json to modules list for machine-readable inventory.

## Enforcement

The worker reads the module policy from the selected Otya installation (the default installation, or the one named by --instance) before queueing or executing a health operation. A custom --config path changes the engine/storage settings but does not redirect module approvals; the operator policy stays with the selected installation. Disabled or unapproved operations are not registered for execution. A module cannot grant itself permission, and the CLI rejects an attempt to grant a capability the compiled module did not request. Configuration entries for modules absent from the current binary may be inventoried, but they are never loaded or executed.

## Current limits

Only statically linked, trusted first-party module code is currently executable. The experimental otya-engine-module-protocol crate now defines bounded IPC framing and launch authentication for a future child process, but there is no third-party process launcher or OS sandbox yet. The registry and protocol are not sandboxes. Dynamic native-library or script loading, package signatures, secure secret handoff, process isolation, OS resource limits, WASI and the management API/Console module screen remain future work. Do not load untrusted module code into the engine process. See [Module Process Boundary](MODULE_PROCESS_BOUNDARY.md).

See [Module Security Model](MODULE_SECURITY_MODEL.md) and [Local Supervisor](LOCAL_SUPERVISOR.md).
