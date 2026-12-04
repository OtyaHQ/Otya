# Decision 0001: Linux-First Foundation (Historical)

- **Status: superseded by [Decision 0002](0002-cross-platform-platform.md).**
- This document records an earlier architecture hypothesis. It is retained for history, not as the current product direction.

## Current interpretation

Otya is a cross-platform application and computing platform, not an operating system. Linux may be used as the first exercised Engine host and development target. The prior ideas of an Otya OS image, Linux-kernel product foundation or custom kernel are not current roadmap requirements.

Use Decision 0002 for all current product, architecture and roadmap decisions.

## Historical proposal

The earlier prototype proposal considered using Linux as the kernel foundation, building an installable Engine above it, developing .ot, bootstrapping in Rust and targeting WebAssembly/WASI. Its rationale was to avoid developing a kernel, drivers, language, compiler, runtime, package system and user experience simultaneously.

That proposal also discussed a future Otya OS image and possible custom-kernel research. Those operating-system deliverables are superseded and must not be treated as planned product work.
