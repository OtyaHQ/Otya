# Otya Platform Roadmap

This is a milestone-based roadmap for a cross-platform application and computing platform—not a replacement operating system. A milestone is complete only when its acceptance evidence exists.

## Phase 0 — Product boundaries and contracts

**Goal:** establish one coherent platform model before implementation expands.

Deliverables:
- Cross-platform platform definition and explicit non-goals.
- One-installation/one-operator isolation model.
- Engine, .ot, runtime, package and module boundaries.
- Host compatibility and phone-first requirements.
- Security, licensing and contribution decisions.

Exit gate:
- Architecture and product boundaries reviewed.
- Existing Otya product owners and data boundaries documented.
- No roadmap item assumes a new kernel, bootable OS or replacement desktop/mobile OS.

## Phase 1 — Portable Engine and bootstrap toolchain

**Goal:** create a working foundation that runs on an existing supported host.

Deliverables:
- Rust workspace and portable core.
- CLI and stable local management interface.
- .ot lexer, parser, type checker and useful diagnostics.
- First compiler target and a small standard library.
- Versioned Engine SDK and application manifest.
- Unit, parser, negative and clean-build tests.

Exit gate:
- A documented .ot example compiles and runs on the declared initial host.
- Engine installation does not replace or modify the host operating system.
- Invalid programs fail with useful diagnostics.
- Build and package outputs are reproducible within the supported toolchain.

## Phase 2 — Portable runtime and capability security

**Goal:** execute independently packaged modules safely.

Deliverables:
- WebAssembly/WASI runtime integration, subject to validation.
- Versioned host interfaces and module ABI.
- Deny-by-default capability grants.
- Resource budgets and bounded request/response handling.
- Runtime diagnostics, test and debugging support.
- Interoperability path for existing languages and SDKs.

Exit gate:
- Denied capabilities are actually denied.
- Resource limits and failure behavior are tested.
- Modules can be built and run independently of Otya-owned infrastructure.

## Phase 3 — Cross-platform hosts and phone-first access

**Goal:** make the same platform usable across existing devices and environments.

Deliverables:
- Linux reference host and automated build/test pipeline.
- Windows and macOS host compatibility work.
- Android and iOS client SDKs and supported local execution profiles.
- Browser/PWA Console and remote management.
- Phone-first project management and supported development workflows.
- Host adapters with explicit capability and compatibility contracts.

Exit gate:
- Each claimed host/device has passing builds, compatibility tests and documented limitations.
- Mobile features are verified on physical devices.
- A user can manage and develop against an installation from a phone without owning a PC.

## Phase 4 — Installation, modules and platform services

**Goal:** make Otya independently useful to operators and application developers.

Deliverables:
- Per-user and administrator installation flows.
- Service supervisor and health checks.
- Package manager, dependency resolution and verified update/rollback.
- Installation-local identity and access controls.
- SQLite and optional PostgreSQL adapters.
- Credential vault and provider adapter framework.
- Jobs, queues, notifications, audit and observability.
- Backup, export and tested restore.
- Console, SDKs and application/module catalogue.

Exit gate:
- A new operator can install, configure, manage, update and recover an Engine installation without an Otya-hosted service.
- Separate projects cannot access one another's data or secrets without explicit grants.
- Package install, interruption recovery, rollback and uninstall pass isolated tests.

## Phase 5 — Integrate the Otya ecosystem

**Goal:** unify the experience without erasing product ownership or breaking production.

Deliverables:
- Versioned integration of OEnd, OID, Opoint, O and OBackup.
- OWeb browser profiles for Otya-owned and customer Opoint experiences.
- One consistent Console, navigation and notification model.
- Preserved product-specific authorization, data stores and release cycles.
- Omy Play remains independently deployable and outside the platform consolidation.

Exit gate:
- Each integration passes end-to-end and isolation testing.
- Production migrations are reversible and backed by verified restores.
- No product is declared integrated based on documentation or a health-only canary.

## Phase 6 — Self-hosting, distribution and ecosystem

**Goal:** make Otya maintainable, distributable and safe for a wider developer community.

Deliverables:
- Compiler implementation in .ot and repeatable self-hosting.
- Signed multi-platform packages, SBOM and provenance.
- Stable public SDK and module compatibility policy.
- Operator documentation, customer installation and recovery guides.
- Approved license, contributor terms, governance and security response.
- Public package and documentation infrastructure.

Exit gate:
- Reproducible bootstrap and signed release evidence.
- External contributors can work through a documented review process.
- Supported platform matrix and upgrade/recovery policy are published.
- Independent operators can install and maintain their own environments.

## Always-on quality requirements

Every phase must preserve:
- Project and installation isolation.
- Backward compatibility or a documented migration path.
- Automated tests and clean-build evidence.
- Security review for permissions, secrets, native code and host adapters.
- Dependency and artifact provenance.
- Performance and resource measurements on declared reference environments.
- Tested installation, upgrade, rollback and recovery.
- Honest status labels: designed, implemented, CI-tested, device-verified and production-deployed.

## Explicit non-goals

- Building a replacement for Windows, Linux, macOS, Android or iOS.
- Creating a new kernel, desktop environment or mobile operating system.
- Requiring users to replace their current operating system or hardware.
- Requiring GitHub, Cloudflare, Firebase, Supabase or Otya-owned cloud accounts for basic Engine operation.
- Moving production identity, business data or media data before compatibility and recovery gates pass.
