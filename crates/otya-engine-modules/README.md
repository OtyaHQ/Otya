# Otya Engine Modules

Installation-local registry and operator approval for statically linked operation modules.

A module declares operation kinds and requested capabilities. The trusted host supplies an independent operator approval, and the registry issues module-specific execution grants. A module can bind handlers only to operation kinds in its manifest.

The current crate does not dynamically load native libraries or scripts and does not sandbox untrusted code. See [the module security model](../../docs/MODULE_SECURITY_MODEL.md).
