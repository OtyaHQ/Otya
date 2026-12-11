# Otya Ecosystem Integration Architecture

**Status:** proposed integration contract for review. This document describes the target architecture; it does not claim that every integration is implemented or deployed.

## 1. Decision: one ecosystem, independent products

Otya is one independently installable, cross-platform computing platform. It is not a new operating system.

The ecosystem has:
- One common Engine and versioned platform contracts.
- One native Otya language and toolchain, with Rust as the bootstrap implementation.
- One SDK and adapter model for supported languages, providers and host environments.
- One coherent operator experience and product catalogue.
- Multiple independent applications, each retaining its own business logic, data authority, permissions and release lifecycle.

**Connected does not mean tightly coupled.** A failure or upgrade in one application must not silently corrupt or take down another application. Do not combine unrelated products into one executable, database, secret namespace or privileged process.

## 2. The platform layers

### Layer A — Otya Engine (the common foundation)

The Engine is installed by an individual or organisation on infrastructure it controls. It owns the local installation boundary and provides:

- Process and service supervision, lifecycle and health reporting.
- Module/package verification, installation, update, rollback and removal.
- Runtime hosting and versioned host interfaces.
- Identity integration, project membership and capability grants.
- Project-scoped configuration and secret references.
- Durable jobs, scheduling, retries and idempotency primitives.
- Audit events, diagnostics, observability and recovery hooks.
- Versioned local management APIs and remote management behind explicit authentication.
- Host adapters for Linux, Windows, macOS and supported mobile/browser clients.

The Engine must remain useful without an Otya-operated cloud. Cloudflare, GitHub, Firebase, Supabase, Resend and other providers are optional adapters, not mandatory platform dependencies.

### Layer B — Language, runtime and developer toolchain

These components are part of the same platform and share versioned contracts:

- `.ot`: Otya source language for application logic, modules, services and automation.
- Rust: bootstrap implementation language for the initial compiler and security-sensitive Engine components.
- Compiler and standard library: parse, type-check, compile and diagnose Otya source.
- Runtime: execute approved compiled modules with deny-by-default capabilities and resource budgets.
- CLI and package tools: build, test, inspect, install, verify, upgrade and recover.
- SDKs: let existing Python, TypeScript, Dart/Flutter and other applications integrate without being rewritten in .ot.

Use `otya.toml` for project and package metadata. Use `.otpkg` for a versioned distributable package when its format is stable. Do not force every file, configuration or existing product to use the `.ot` extension.

### Layer C — Shared platform services

These are reusable, installation-owned capabilities. A service is shared only through an explicit, versioned API and project-scoped grant:

| Service | Responsibility |
|---|---|
| Identity and access | Authentication, sessions, groups and scoped authorization |
| API and integration gateway | Service discovery, provider adapters and routing |
| Secrets | Encrypted credentials and scoped secret references |
| Notifications | Email, OTP, push and in-app delivery through replaceable providers |
| Jobs and events | Durable work, scheduling, retries and event delivery |
| Storage adapters | Common interfaces over project-owned databases and object stores |
| Audit and observability | Security-relevant events, health, logs and diagnostics |
| Backup and recovery | Export, protected backups, restore verification and recovery records |
| Developer catalogue | Approved modules, SDKs, documentation and compatibility metadata |

Shared services must not become a shortcut around application authorization. A valid login is not permission to read every application's data.

## 3. First-party product responsibilities

| Product | Owns | Connects through |
|---|---|---|
| OEnd | Existing backend, API and service integration responsibilities | Engine service adapter and versioned service contracts |
| OID | Existing identity and account-security authority until a verified migration is approved | Identity adapter, token validation and scoped authorization |
| Opoint | Business workflows, company permissions and financial/business data | Engine SDK, OID identity and approved OEnd services |
| O | Private AI and owner-assistant experience | Scoped management APIs; no unrestricted database access |
| OWeb | Browser workspace, management Console and web product experiences | Same versioned APIs used by other clients |
| OBackup | Backup orchestration, backup inventory and restore evidence | Explicit export/snapshot APIs and verified restore procedures |
| OHub | Public developer and partner documentation | Published specifications, SDK references and release metadata |
| Omy Play | Independent local-first media product | Optional, explicitly approved shared identity/notification interfaces; no forced consolidation |

These responsibilities describe the integration target. Existing deployed systems remain authoritative until a specific migration is implemented, tested, reversible and approved.

## 4. One operator, many isolated projects

An Engine installation belongs to one individual or organisation. That operator may manage multiple projects, applications, environments and teams.

Each project must have its own:
- Data authority and storage namespace.
- Application authorization rules and service identities.
- Secrets and configuration namespace.
- Runtime modules, capabilities and resource budgets.
- Audit context, release history and rollback lifecycle.

Cross-project access is denied by default. A project may call another project's service only through an authenticated API with an explicit grant, declared audience, narrow scopes, bounded input/output and auditable identity.

Separate operators run separate Engine installations. There is no mandatory global Otya customer database or Otya-operated control plane.

## 5. The integration contract

Every product or provider connects through a versioned adapter contract. An adapter must declare:

1. Stable component ID, owner and version.
2. API/contract version and supported Engine versions.
3. Required capabilities and exact scopes.
4. Authentication method, secret references and token audience.
5. Input/output schemas, validation and error model.
6. Timeouts, retries, idempotency and unknown-outcome behavior.
7. Health checks, observability and audit events.
8. Data accessed, data stored and retention responsibility.
9. Failure isolation, disablement and rollback behavior.
10. Compatibility and security test evidence.

A manifest declaration is a request, not automatic authorization. An integration must fail closed when a required permission, signature, identity or contract check is missing.

### Canonical request context

Platform service calls should carry a common, validated context:
- installation identifier;
- project identifier;
- calling component and version;
- authenticated subject or workload identity;
- intended audience;
- granted scopes/capabilities;
- request/correlation identifier;
- deadline and idempotency key where applicable.

Do not trust caller-supplied project IDs or scopes without verifying them against the authenticated grant. Never forward one product's broad credentials to another product.

### API compatibility

Use explicit API versions and published schemas. Prefer additive changes within a supported compatibility window. Breaking changes require a new major contract, migration instructions and compatibility tests. No service may silently change the meaning of an existing field or permission.

## 6. One user experience, multiple clients

The web Console, Android client, iOS client and desktop interfaces are clients of the same versioned management and application APIs. They must not reimplement security-sensitive business rules independently.

The phone-first requirement means a user must be able to manage supported projects and workflows from a phone without owning a PC. It does not mean every Engine workload must run on the phone: it may run locally, on a customer server or in infrastructure chosen by the operator.

Linux is the first engineering reference target. Windows, macOS, Android, iOS and browser support are earned separately through builds, compatibility tests, security checks and real device/browser acceptance evidence. Otya does not replace host operating systems, kernels, drivers or native user interfaces.

## 7. One repository strategy without forcing one database

Keep the Otya platform repository as the source of truth for:
- Engine, runtime and toolchain code;
- public API and module contracts;
- SDKs and shared conformance tests;
- package specifications and signing policy;
- platform architecture, security and compatibility policy;
- the first-party component catalogue and integration test harness.

Existing product repositories and deployed services may remain separate while they are being integrated. Connect them through versioned SDKs, adapters and contract tests. Move code into this repository only when a concrete engineering benefit outweighs the migration and release coupling.

Do not create a giant monolith or merge product databases as a shortcut. A future workspace can coordinate several repositories using pinned versions and a single compatibility matrix.

Suggested target layout as code is integrated:

```text
otya/
  crates/
    engine/             # portable Engine core
    runtime/            # execution and capability host
    compiler/           # Rust bootstrap compiler
    package/            # manifest, verification and lifecycle
    supervisor/         # service and worker lifecycle
    contracts/          # shared protocol/schema definitions
  language/
    spec/               # .ot language specification
    std/                # standard library
    examples/           # executable .ot examples
  sdk/
    rust/
    typescript/
    python/
    dart/
  clients/
    console-web/
    android/
    ios/
    desktop/
  services/
    identity-adapter/
    notification-adapter/
    jobs/
    audit/
    backup/
  products/
    opoint-integration/
    owner-assistant-integration/
    oweb/
    ohub/
  tests/
    conformance/
    integration/
    security/
    portability/
  docs/
    architecture/
    security/
    operations/
```

This is a target layout, not a claim that every directory or client already exists. OEnd, OID, OBackup and existing product services can remain separately deployable behind the corresponding adapters.

## 8. Unified build, test and release discipline

One platform does not require one simultaneous production deployment. Use a coordinated release process with independently deployable components:

1. Build and test each changed component.
2. Validate API schemas and adapter compatibility.
3. Run cross-component contract and end-to-end tests.
4. Run security, permission-isolation and secret-boundary tests.
5. Run portability checks for every claimed host target.
6. Produce versioned, signed artifacts with provenance and an SBOM.
7. Test installation, upgrade, rollback, backup and restore in isolated environments.
8. Promote a component only after its acceptance gates pass; preserve independent rollback.

Track feature status accurately: designed, implemented, CI-tested, host/device-verified, previewed or production-deployed. A green CI run on an unmerged branch is not a release or proof of production readiness.

## 9. Safe integration order

1. **Freeze the product boundaries:** approve this architecture and keep the cross-platform—not-OS decision authoritative.
2. **Integrate the Engine foundation:** resolve the foundational Rust workspace and merge dependencies in order; do not skip review of draft PRs.
3. **Stabilize contracts:** identity context, project isolation, capability grants, package metadata, module ABI and service API versions.
4. **Complete the runtime/toolchain path:** compile and run a real .ot example, then enforce capability and resource limits.
5. **Connect shared services:** identity, integration gateway, secrets, notifications, durable jobs, audit and backup through adapters.
6. **Connect products one at a time:** OEnd/OID first as service foundations, then Opoint and O, then OWeb/OBackup/OHub. Keep Omy Play independent and optional.
7. **Deliver phone-first and host support:** share APIs and verify each client/host independently.
8. **Run end-to-end acceptance:** test login, scoped access, business workflows, notifications, recovery, upgrades and failure isolation across the connected ecosystem.

No production identity, business data, credentials or deployment should be migrated merely to make an architecture diagram look unified. Every migration needs an owner, verified backup, compatibility test, rollback plan and explicit approval.

## 10. Definition of a connected Otya ecosystem

Otya can be called integrated only when:
- one operator can install and manage the Engine without an Otya-hosted dependency;
- projects and products have enforceable isolation;
- shared identity works without bypassing product-level authorization;
- versioned adapters connect the required first-party products;
- a user can complete supported workflows from web and phone clients;
- notifications, durable jobs, audit and backup work across the relevant services;
- cross-component tests prove both successful workflows and denied access;
- upgrades and failures can be recovered without corrupting another product;
- releases have signed artifacts, compatibility evidence and documented support status.

Until then, describe the architecture as the integration target and identify each implemented connection separately.
