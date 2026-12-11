# Otya

**Otya is an independently installable, cross-platform application and computing platform.**

> Status: experimental foundation. Otya is not a replacement operating system, kernel, Linux distribution or mobile operating system. It runs on top of existing operating systems and customer-controlled infrastructure.

## The idea

Build one platform that lets individuals, developers and organizations create, install, connect and operate applications and digital services across the devices and infrastructure they already use.

Otya must not require every user to run Otya-owned servers. Each installation belongs to its operator and controls its own projects, users, data, integrations, permissions and deployments.

## Platform components

- **Otya Engine** — the portable Rust foundation: application runtime hosting, services, permissions, local APIs, package lifecycle, diagnostics and deployment coordination.
- **Otya Language (.ot)** — the native language for building Otya applications, modules, services and automation.
- **Otya Toolchain** — compiler, formatter, test runner, package manager, diagnostics and developer CLI.
- **Otya Runtime** — executes supported Otya packages through versioned, portable interfaces and explicit capability grants.
- **Otya Platform Services** — optional installation-local capabilities such as identity, access control, storage, secrets, jobs, notifications, integrations, observability and recovery.
- **Otya Console and SDKs** — browser, desktop and mobile interfaces for people and developers to manage and build with the platform.

These are parts of one platform. They are not a new operating system.

## Run where people already work

Otya is designed to run across supported existing environments:

- Linux, Windows and macOS hosts.
- Android and iOS devices through supported mobile clients and, where platform restrictions allow, local runtime components.
- Web browsers and progressive web experiences.
- Customer-owned servers, private infrastructure and cloud environments.
- Phone-first development and remote management, so a user can work from a phone without owning a PC. Workloads may run locally or on infrastructure the user controls.

The host operating system remains responsible for boot, kernel, hardware drivers, process scheduling and its native desktop/mobile environment. Otya uses supported host interfaces; it does not replace them.

The Rust implementation currently uses Linux CI and development targets. Windows, macOS, Android, iOS and browser support must each be earned through real build, compatibility, security and device tests. Do not claim a target is supported merely because an architecture document names it.

## One installation, one operator

The core isolation rule is:

- One Otya installation belongs to one individual or organization.
- That operator can manage multiple projects, applications, environments, users and teams.
- Every project keeps its own data authority, permissions, credentials, configuration and lifecycle.
- Shared services are opt-in and granted by explicit project-scoped permissions.
- Separate operators run separate installations; there is no mandatory global Otya customer database or vendor-operated control plane.

A platform installation can be local, on a customer-owned server, or in the customer's chosen cloud. The operator chooses where workloads and data live.

## The .ot language and packages

The .ot extension identifies Otya source code. The language is intended for application logic, services, modules and automation. The compiler and self-hosting toolchain are under development.

Configuration and package metadata remain structured formats such as otya.toml. A future .otpkg format can package compiled modules, metadata and dependency information. Its binary layout, signing rules and repository protocol are not stable yet.

Not every file must use .ot, and Otya should integrate with existing languages and tools rather than force every task into one language. Rust is the bootstrap implementation language; Python, TypeScript, Dart and other ecosystems can integrate through stable SDKs and APIs.

## Relationship with the existing Otya ecosystem

The unified platform should integrate existing projects without forcing them into one codebase or database:

- **OEnd** — existing backend, API gateway and service integration layer.
- **OID** — existing Otya identity and account-security service.
- **Opoint** — business operations and financial application.
- **O** — private AI and owner-assistant application.
- **OWeb** — browser workspace and Otya web experiences.
- **OBackup** — backup and recovery services.
- **OHub** — public developer and partner documentation.
- **Omy Play** — separate local-first media product; it remains outside the unified product consolidation.

Existing products keep their data ownership and authorization rules. Engine adoption happens through reviewed, versioned interfaces and reversible migrations—not by silently replacing production services.

## Technology direction

- Rust for the portable Engine core and security-sensitive components.
- WebAssembly/WASI and the Component Model as an initial portable module target, subject to validation.
- Linux as the first fully exercised development/host target, not the definition of Otya.
- SQLite for embedded deployments and PostgreSQL as an optional server database adapter.
- Python and Dart/Flutter SDKs as optional integrations, not required runtimes.
- Cloudflare, GitHub, Firebase, Supabase, Resend and other providers as optional adapters. Users own their provider accounts and credentials.

These are implementation directions, not claims that every adapter or platform is complete.

## Development status

The repository currently contains architecture and language specifications. The experimental Rust Engine implementation is being developed on review branches and is not yet merged into main. The .ot compiler, complete Engine services, installer, cross-platform release packages and integrated Console remain unfinished.

A feature is complete only after implementation, automated tests, supported-host/device verification, security review and release evidence. Design documents and successful CI runs on an unmerged branch are not production releases.

## Licensing and community

This repository does not yet have an approved license and contributor agreement. Public visibility alone does not grant permission to reuse, redistribute or modify the code. Approve the license, trademark policy, contribution terms and governance before accepting external code contributions.

## Start here

- [Platform boundaries and product invariants](docs/PLATFORM_BOUNDARIES.md)
- [Unified ecosystem integration architecture](docs/ECOSYSTEM_INTEGRATION.md)
- [Platform architecture](docs/ARCHITECTURE.md)
- [Otya Language 0.1 draft](docs/LANGUAGE_V0_1.md)
- [Bootstrap and self-hosting](docs/BOOTSTRAP_AND_SELF_HOSTING.md)
- [Roadmap and acceptance gates](docs/ROADMAP.md)
- [Current product decision: cross-platform platform, not an OS](docs/decisions/0002-cross-platform-platform.md)
- [Historical foundation decision](docs/decisions/0001-platform-foundation.md)
- [Contributing guidance](CONTRIBUTING.md)
- [Security policy](SECURITY.md)
