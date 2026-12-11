# Otya — Unified Platform and Ecosystem Architecture

**Status:** target architecture and consolidation policy. This document describes how the Otya products fit together; it is not evidence that every planned module or integration is already shipped.

## 1. The product being built

Otya is **one independent, installable digital systems platform**. It gives an individual or organisation one Engine, one native development toolchain, a consistent set of service contracts and optional modules for building and operating many kinds of digital products.

Otya is not a new Windows, Linux, Android, iOS or macOS. It uses the host operating system and infrastructure selected by the operator. It is not a replacement for Python, Rust, TypeScript, Dart or other established languages. The native `.ot` language is one way to build systems that run on Otya; existing languages remain supported through SDKs, APIs and adapters.

The goal is not a collection of unrelated Otya-branded projects, each rebuilding identity, storage, deployment, notifications and operations independently. The goal is one platform with shared, versioned foundations and clearly separated product modules.

## 2. One product does not mean one giant executable

"One Otya project" means one product identity, one architecture, one set of platform rules, one installation and upgrade model, one developer experience and compatible APIs.

It does **not** mean:
- one enormous process containing every feature;
- one database shared by every product;
- every module must be installed by every operator;
- all products must be deployed to one provider;
- every product team must use the same programming language;
- a failure in one product should stop every other product.

The platform is modular. Products may remain in separate repositories and deploy independently while using the same Engine contracts. Repository consolidation should happen only when it improves shared development, release and security management; it must never be done merely to make the repository count smaller.

## 3. The unified architecture

```text
                         OTYA
              One platform / one product
                            |
          +-----------------+-----------------+
          |                 |                 |
       ENGINE             TOOLCHAIN         CONSOLE
   install/runtime      .ot compiler,       operator UI,
   lifecycle/core       formatter, test,    setup, status,
   permissions          packages, SDKs      projects
          |                 |                 |
          +-----------------+-----------------+
                            |
                  VERSIONED PLATFORM CONTRACTS
        identity context | capabilities | events | jobs
        storage | audit | secrets | notifications | files
          provider adapters | deployment | backup/restore
                            |
          +-----------------+-----------------+
          |                 |                 |
      PRODUCT APPS       FIRST-PARTY        EXTERNAL
      and APIs            MODULES           ADAPTERS
          |                 |                 |
       OEnd, OID,       audit, messaging,   Cloudflare,
       OPoint, O,       commerce building   GitHub, Resend,
       Omy Play,        blocks, workflows,  Firebase, SMTP,
       OWeb, OHub       domain services     databases, APIs
          |
    Each product retains its own user-facing experience,
    domain authorization, data authority and release lifecycle.
```

A product may run as an independent service, an application hosted by Otya, an embedded library or a host-specific deployment component. It uses only the Engine capabilities explicitly granted to it.

## 4. The platform layers and their responsibilities

| Layer | Owns | Must not become |
|---|---|---|
| Otya Engine Core | Lifecycle, portable contracts, operation context, permissions, module registry and host-neutral runtime primitives | A product's business database or a hosted SaaS control plane |
| Otya Runtime and Hosts | Running approved workloads on Linux, embedded hosts, Workers or other supported targets | A new operating system or a provider-specific core |
| Otya Language and Toolchain | `.ot` syntax, compiler, type checking, package/build tooling, standard library contracts and debugging | A replacement for Rust/Python/TypeScript or the only allowed language |
| Otya Console | Installation setup, project inventory, configuration, access grants, health, releases, backups and audit | A required cloud account or a remote Otya-managed dashboard |
| Otya Identity | Optional identity realm for one installation, authentication, sessions and machine identities | Cross-installation global accounts or product-specific business authorization |
| Otya Modules | Reusable capabilities such as audit, messaging, jobs, files, commerce primitives and workflows | A backdoor around capability checks or another product's source of truth |
| Otya Connect | Operator-owned provider connections, secret references, scopes and adapter health | Mandatory provider accounts or hidden credential sharing |
| Product Applications | Product UI, user experience, domain rules, authoritative records and product release | A second copy of generic Engine infrastructure |
| Host/Provider Adapters | Translating Otya contracts to Linux, Cloudflare, databases, email, payment and other APIs | Business policy or implicit provider success |

The Rust codebase is the current implementation technology for the Engine and bootstrap compiler. It is not a requirement that every application or module be written in Rust.

## 5. Product map

These names describe the current ecosystem roles and intended integration direction. Status and migration must be checked before changing any live service.

| Product | Owns | Shared Otya relationship |
|---|---|---|
| Otya Engine | Installable platform, runtime, capabilities and lifecycle | Foundation used by the ecosystem and independent operators |
| OEnd | Existing backend/API gateway and product integrations | First controlled Engine integration host; routes approved service calls |
| OID | Existing identity service | Remains the identity authority during migration; later integrates with installation identity contracts without forcing a global identity |
| OPoint | Retail, inventory, company/branch rules and financial records | May consume generic Engine jobs, audit and notifications; keeps its ledger and business authorization |
| O | Private owner-facing product and privileged approvals | Uses OEnd/OID authorization and approved Engine operations; keeps owner data and approval policy |
| Omy Play | Consumer media experience, playback and local media library | Uses shared update/catalogue/asset APIs where useful; offline playback remains independent |
| OWeb | Current OWeb README describes an OPoint browser workspace; OEnd/OHub docs also describe OWeb as the public Otya website. Its canonical scope is unresolved. | Keep it as a browser frontend with no independent business data authority. Resolve the naming/scope conflict before moving source, routes or deployments. |
| OHub | Public developer and partner documentation | Remains documentation-only; publishes safe product, API and integration guidance. |
| OBackup | Backup/recovery domain referenced in OEnd architecture material; standalone repository and current implementation owner not yet identified. | Do not describe it as a shipped standalone module until repository, key custody, restore authority and test evidence are verified. |

The exact product scope may evolve, but every product must have an explicit owner for data, authorization, service availability and releases.

## 6. Shared services: build once, grant explicitly

The Engine should provide reusable, product-neutral capabilities only where they can be defined and tested independently of a product's business rules.

Shared service candidates include:
- authentication context and service identity;
- role/capability evaluation primitives and audit events;
- durable jobs, scheduling, idempotency, retries and reconciliation;
- event delivery and webhook inbox/outbox;
- notifications and email transport;
- file and object-storage interfaces;
- secret references and provider connections;
- deployment planning, health reporting and release coordination;
- backup manifests, checksums and restore verification tools.

A module requests named capabilities. The operator grants them to a project, application or component for a defined environment. Default is deny. Revoking one grant must not silently grant a replacement route or alter another project's permissions.

Business modules remain responsible for domain invariants. For example, generic job processing can be shared, but OPoint owns ledger entries and transaction approval. Generic authentication can be shared, but the product decides whether a signed-in user may approve a sale or access a private record.

## 7. Data, identity and installation ownership

Each operator installs and controls a separate Otya environment. That installation owns its configuration, signing keys, credentials, local identity realm if enabled, project inventory, audit and selected storage.

Within one installation:
- selected products may use the same login realm when explicitly configured;
- each product keeps its own domain data and authorization rules;
- services communicate through authenticated, versioned contracts;
- sharing data requires an explicit API or export/import agreement, not direct access to another product's database;
- provider credentials are held by the operator and scoped to specific resources/environments.

Across different Otya installations, no users, keys, data, credentials or control-plane state are shared by default. No mandatory Otya-hosted account, heartbeat, cloud database or remote control plane is required.

## 8. One developer and operator experience

The intended experience is one coherent set of tools:
- one Otya installation kit and upgrade channel;
- one operator console and one coordinated CLI;
- one `.ot` compiler/toolchain integrated with Engine projects;
- one module and adapter catalogue with compatibility declarations;
- one versioned API and capability model;
- one diagnostics, audit, backup and recovery approach;
- optional SDKs for Rust, TypeScript, Python, Dart and other host ecosystems.

The `.ot` toolchain is now exposed under the coordinated `otya lang` command group inside the existing Engine CLI. The standalone `otya-lang` binary remains only as a compatibility alias while existing scripts migrate.

## 9. Repository and release strategy

The Otya Engine repository is the source of truth for platform core, shared contracts, compiler/toolchain and first-party modules that are genuinely generic.

Product repositories may remain separate because they have independent release cadence, data authority, security policy and deployment lifecycle. They must depend on published or versioned contracts rather than private source paths. Shared SDKs, schemas, API descriptions and CI templates should be maintained centrally and versioned.

A repository may be moved into a workspace/monorepo only after:
1. ownership and license are clear;
2. build and release dependencies are documented;
3. secrets, deployment environments and production data remain isolated;
4. product-specific rollback remains possible;
5. the move does not weaken code review or contribution permissions.

Do not merge OEnd, OID, OPoint, O, Omy Play or OBackup into the Engine's runtime or database simply to achieve a single repository.

## 10. Integration and migration order

1. Stabilise Engine core interfaces, application SDK, identity context and capability grants.
2. Publish a versioned language/toolchain interface and use `.ot` to build small Engine-native modules.
3. Complete the private OEnd-to-Engine canary and prove authenticated, bounded service communication.
4. Integrate non-financial shared services first: health, audit, notifications, durable jobs and event delivery.
5. Pilot OPoint in staging using generic capabilities while retaining its ledger and authorization.
6. Pilot Omy Play metadata/update integrations without making playback depend on Engine connectivity.
7. Integrate O's approved operational tasks through existing OEnd/OID authorization.
8. Publish stable product/partner APIs and OWeb/OHub developer integration.
9. Connect OBackup through versioned backup and restore contracts, keeping keys and recovery authority under its defined owner.

Every migration needs a parity checklist, staging evidence, backup, rollback plan and explicit owner approval. Existing production routes, databases, credentials and domain names must not be changed as part of architecture documentation or an unrelated compiler release.

## 11. What is implemented versus planned

The repository currently contains the Rust Engine workspace, application SDK, module and package contracts, a Cloudflare Worker adapter, an experimental `.ot` compiler/VM, the shared `otya-engine-contracts` crate and the storage-backed `otya-engine-events` outbox. The SDK, module registry and supervisor share capability validation. The outbox supports installation/project/environment isolation, idempotency, leased delivery, retries, dead-letter redrive and producer writes in the same storage transaction as business records. Its SQLite persistence and rollback behavior are covered by integration tests. The compiler currently supports its documented bootstrap subset, including typed Unit functions and parameters, scoped variables, conditionals and loops.

The complete operator console, production identity issuer and token verifier, network event broker/transport and continuously running delivery worker, end-to-end OEnd/OID product adapters, stable public APIs, full standard library, structured/generic `.ot` types, module/import resolution, hardened untrusted-code sandbox, provider catalogue and most shared business services are still future work. The durable local outbox foundation exists, but external product delivery is not yet connected. The current `.ot` bootstrap includes typed parameters, Unit and primitive value returns, expression calls, block scopes and control flow; it does not yet resolve real modules or invoke Engine capabilities. Product integrations are pilots and must not be described as production-complete without separate evidence.

## 12. Acceptance rule

Otya is becoming one coherent platform when a new operator can install it once, create multiple isolated projects, build workloads with `.ot` or an existing language, grant only the required capabilities, connect operator-owned providers, observe and back up those workloads, and update/rollback one product without breaking another.

The same platform must remain useful to a single individual, a small organisation, a large organisation or a public-service operator without requiring them to use every product or share infrastructure with another Otya installation.
