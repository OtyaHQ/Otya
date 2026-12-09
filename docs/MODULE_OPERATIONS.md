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

## Publisher trust

The installation keeps its explicitly trusted Ed25519 publisher keys separately from module approvals:

- Default instance: $XDG_CONFIG_HOME/otya-engine/publishers.toml.
- Named instance: $XDG_CONFIG_HOME/otya-engine/instances/NAME/publishers.toml.
- The file is owner-only (0600) inside the private configuration directory (0700), uses schema version 1, and is atomically replaced.
- Unknown keys are not trusted. Revoked keys remain in the trust inventory and fail package verification. Publisher trust is independent of module enablement and capability approval.

List the trusted publisher keys:

```sh
otya publishers list
```

Explicitly trust a publisher's 32-byte Ed25519 public key (64 hexadecimal characters):

```sh
otya publishers trust --public-key 64_HEX_CHARACTERS
```

Revoke a publisher key by its generated key ID:

```sh
otya publishers revoke ed25519:KEY_ID
```

All publisher commands accept `--instance NAME`; `list` also accepts `--json`. Only add a key after independently verifying the publisher's public key through a trusted channel. These commands manage local publisher trust; they do not install, launch or approve any module.

## Enforcement

The worker reads the module policy from the selected Otya installation (the default installation, or the one named by --instance) before queueing or executing a health operation. A custom --config path changes the engine/storage settings but does not redirect module approvals; the operator policy stays with the selected installation. Disabled or unapproved operations are not registered for execution. A module cannot grant itself permission, and the CLI rejects an attempt to grant a capability the compiled module did not request. Configuration entries for modules absent from the current binary may be inventoried, but they are never loaded or executed.

## Current limits

Only statically linked, trusted first-party module code is currently executable. The experimental otya-engine-module-package crate verifies signed canonical manifests and executable digests; the Linux CLI can persist publisher trust roots per installation. The otya-engine-module-protocol crate defines bounded IPC framing and launch authentication for a future child process. There is still no third-party package installer, process launcher or OS sandbox. Publisher trust does not grant module approval. Dynamic native-library or script loading, durable installation-ledger integration, safe package extraction, protected secret handoff, process isolation, OS resource limits, WASI and the management API/Console module screen remain future work. Do not load untrusted module code into the engine process. See [Module Process Boundary](MODULE_PROCESS_BOUNDARY.md).

See [Module Security Model](MODULE_SECURITY_MODEL.md) and [Local Supervisor](LOCAL_SUPERVISOR.md).


## Otya package container and installation

The `.otpkg` v1 container is intentionally not a general archive. It contains exactly one executable payload and no file paths, symlinks, hardlinks or nested entries:

1. Eight-byte magic: `OTYAPKG1`.
2. Four-byte big-endian signed-manifest length (1–65536 bytes).
3. Eight-byte big-endian executable length (1–512 MiB).
4. The strict TOML `SignedModulePackage` manifest envelope.
5. Exactly the declared executable bytes; trailing bytes are rejected.

Install with:

```sh
otya packages install --file MODULE.otpkg
```

Add `--instance NAME` for another local installation, or `--json` for machine-readable output. The installer holds a per-installation lock, reads the selected installation's publisher trust and rollback ledger, and rejects unknown/revoked keys, invalid signatures, digest mismatches, rollback candidates and unsupported module API versions.

Files are staged beneath the installation's private data directory. The executable starts as mode 0600 (not executable), is verified from the same open file descriptor, then sealed to mode 0500. The signed manifest remains mode 0600. Otya syncs staged data, atomically publishes an immutable release directory, and only then atomically records the release in `module-installs.toml`. A package is reported as installed only after the ledger commit. Reinstalling the identical recorded release is idempotent.

**Installation is not execution approval.** The command reports `launchable: false`. It does not enable the module, grant capabilities, start it or load it into the engine. No third-party module can execute in this build.

Crash boundary: failures during an ordinary install remove the private staging directory. A machine/process crash may leave an unregistered `.staging-*` directory; a crash after version-directory publication but before ledger replacement may leave an orphaned immutable version directory. The ledger is ordered so it never intentionally points to a version that has not been published, but automatic orphan recovery/garbage collection is not implemented yet. Do not manually mark or launch such a directory as installed.

## Signed package verification

Verify a publisher-signed manifest and the exact executable bytes against the selected installation's persisted publisher trust and anti-rollback ledger:

```sh
otya packages verify --manifest MODULE.otmanifest.toml --executable MODULE_BINARY
```

Add `--instance NAME` to select a separate installation, or `--json` for machine-readable output. The manifest is strict TOML and capped at 64 KiB; executable hashing is streamed and capped at 512 MiB. Verification fails closed for unknown or revoked publisher keys, invalid signatures, unsupported module API versions, digest mismatches and rollback candidates. It reads the trust store and ledger but does not modify either one.

A successful verification is not an installation approval: the command does not copy files, enable a module, grant capabilities, launch a process or execute code. Third-party module execution remains disabled.

## Installed package ledger

The Linux installation reserves an owner-only `module-installs.toml` file for durable rollback state. It is loaded with strict schema/record validation, bounded to 128 KiB, rejected if its target is a symlink or non-regular file, and updated through the same atomic private-file replacement primitive used by module policy.

Inspect the ledger without changing it:

```sh
otya packages ledger --initialize
otya packages ledger --json
```

Use `--initialize` to create an empty ledger if none exists; this never overwrites an existing file. The inventory is currently expected to be empty because third-party package installation is not yet implemented. A package that merely passes signature verification is not considered installed and must not advance the rollback ledger. The future installer must write a ledger entry only after it has safely staged, verified, committed and made the executable available at its final protected path. Until then, no third-party module is launchable.
