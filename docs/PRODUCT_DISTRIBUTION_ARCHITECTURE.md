# Otya product distribution architecture

**Status:** accepted product direction; implementation is staged and incomplete.  
**Decision date:** 2026-12-01.

## 1. The product model

Otya Engine is an independently installable **application platform and runtime foundation**. It is not an operating system, a Windows replacement, a Linux distribution, a hypervisor or a hosting company.

An operating system or managed host provides the machine/runtime environment. Otya Engine runs on top of that environment, or is embedded inside a host application. It supplies reusable application capabilities, stable runtime contracts, security and permission boundaries, integration adapters, packaging/install tools, configuration, diagnostics and lifecycle management.

The Engine must support applications that are not made by Otya. It must not require a central Otya account, a connection to an Otya-hosted service, or a shared Otya customer database.

The intended layering is:

```text
Customer-owned operating environment
  Linux / Windows / Android host / Cloudflare / AWS / other supported host
        |
        v
Otya Engine core + host adapter + optional local supervisor/control plane
        |
        +---- Opoint distribution
        |       business API + mobile app + product modules
        |
        +---- OWeb distribution
        |       authenticated browser workspace for Opoint users on computers
        |
        +---- other third-party distributions built on Otya
```

The portable Rust core, a full operator installation and an Otya-powered product distribution are different deliverables. They must not be described as one executable or one oversized package.

## 2. The Engine is a platform, not an operating system

The Engine provides reusable building blocks such as:

- a portable Rust core and stable, versioned APIs/SDKs;
- application and module lifecycle contracts;
- host adapters for supported operating environments;
- provider/database integration interfaces and capability checks;
- permission and resource boundaries;
- configuration, diagnostics, health and observability interfaces;
- installation, upgrade, version compatibility and recovery tooling;
- optional local services and a control plane for the operator.

A workload should execute in its chosen host/runtime. The management plane configures and manages it but should not be in the hot path of every application request. Once deployed, an application should continue serving requests if the customer's laptop or local management UI is offline.

Otya does not boot the computer, replace its kernel, manage its hardware as a general-purpose OS, or force every product to run on one cloud vendor. Linux is an early native host target; Cloudflare Workers are one host adapter, not the definition of Otya.

The optional full Engine installation may include a local supervisor, management API and browser console. A small application can instead embed the Engine core and omit those services.

## 2A. First-party Otya language and multi-language runtime

Otya's own `.ot` language is a first-party language/toolchain for authoring applications and modules that target the Engine. It is not the Engine itself and must not become a hard requirement for every product.

The architecture has four distinct layers:

1. **Engine core/runtime:** language-neutral stable contracts, host adapters, capabilities, permission boundaries and application lifecycle.
2. **Language toolchains:** the first-party `.ot` compiler/formatter/package tooling, plus supported Rust, Python, JavaScript/TypeScript and WebAssembly/component workflows where their runtime contracts are available.
3. **Distribution packaging:** a compiled or packaged module declares its Engine/API compatibility, target hosts, capabilities, dependencies and signatures through the distribution contract.
4. **Product distributions:** Opoint, OWeb and third-party applications combine modules, services and client packages into an installable product.

The .ot toolchain should compile to a documented, portable Engine target (for example a versioned bytecode/WASM/component ABI chosen after prototype and benchmark work). Do not invent a separate incompatible runtime for every language. Define a stable host ABI and capability/import model first; then each language frontend targets it.

The Engine must never require every customer application to be written in .ot. A customer may build an application in Rust or Python, use a supported web client, or combine languages. The core does not inspect or know which company installed it; installation-specific config and secrets are owned by that customer's Engine instance.

The .ot compiler, standard library, package manager, debugger and language server are **not yet implemented in the current Engine branch**. They are separate deliverables and require their own conformance, security, reproducible-build and compatibility tests. The current CLI and `otya.distribution/v1` parser do not imply an .ot compiler exists.

## 3. Product distributions

A distribution is a versioned, installable product package built on the Engine. It declares its Engine compatibility, components, host targets, required capabilities, integration contracts, installation lifecycle and update policy.

### Opoint

Opoint is the business application distribution. It is the product we provide to a customer, including its business functionality, server/API components and supported app clients.

The Opoint product should be independently installed for each customer company in infrastructure the customer controls. The default isolation boundary is one company installation, not a shared Otya-hosted multi-company service. A company can run multiple branches, outlets or departments inside its own Opoint installation where the Opoint business model allows it.

Opoint may have multiple client channels:
- mobile application(s), when the relevant client package is available;
- OWeb, the companion browser experience;
- a native desktop/computer application, which remains a separate deliverable and must not be represented as already built until its source, packaging and release pipeline exist.

The Opoint distribution owns its application rules, API contract, data model and database migrations. It must integrate with a database chosen and controlled by the customer, using a supported Engine database adapter. Cloudflare D1 is one possible adapter/hosting option, not a mandatory database for every Opoint customer.

### OWeb

OWeb is the authenticated browser workspace for users who access their Opoint installation from a computer or another browser-enabled device. It is the Opoint browser client, not a public marketing-site builder or a separate business backend. It is not a replacement for the Opoint Android client or a native desktop executable.

OWeb depends on a compatible Opoint API and installation. It uses authenticated, versioned Opoint endpoints for workspace and business operations. Any intentionally unauthenticated route must be explicitly approved by Opoint; OWeb must not expose private company, staff, customer or financial records as public website content. OWeb must not bypass Opoint authorization by connecting directly to the primary business database.

OWeb may be installed alongside Opoint in the customer's environment and mapped to a customer-controlled workspace domain. Its static assets and server-side session/BFF components are deployed to the customer's selected host. Otya does not host the customer's workspace by default.

The OWeb repository now has an initial static browser-workspace shell, configuration checks and a build workflow. The authenticated Opoint API integration, secure session bridge and full workspace remain incomplete. The existing Cloudflare OWeb example is only a proposed resource contract; it is not proof of a finished website.

### Other products

Other Otya products or third-party developers can create separate distributions using the same Engine. Opoint-specific business concepts must not leak into the generic Engine core.

## 4. Customer-owned installation and data boundary

For a standalone customer delivery:

1. The customer receives the Opoint and/or OWeb product package and the required Engine components/host adapters.
2. The customer, or an authorized installer acting for them, installs it into infrastructure they control.
3. The customer chooses and pays for their host, domain, database, storage and external provider accounts.
4. The product is configured to connect to the customer's selected database and other services.
5. Application data, customer records, credentials, logs and backups remain within the customer's selected environment unless the customer explicitly configures an external service.
6. Separate companies receive separate installations, secrets, databases or database schemas with enforced isolation, identity boundaries and independent upgrade controls.

The default is no Otya-operated shared hosting, no cross-company shared runtime, no silent remote heartbeat and no central Otya customer database. Support diagnostics or telemetry must be separately disclosed, opt-in, minimized and controllable.

The Engine may offer a local or customer-hosted control plane for that installation. It is an administration tool, not a place where Otya centrally aggregates every customer's business data.

## 5. Database integration rules

**Customer-owned database is the default system of record.** Opoint must not require the customer to move their data into Cloudflare D1, Supabase, Firebase or any other vendor simply because an example or first adapter uses it.

The Engine needs a provider-neutral database adapter contract. A distribution declares the database capabilities and versions it supports; an adapter implements connection, health checks, transactions, migrations, pooling, TLS and safe query/driver behavior for that database.

Initial implementation order should be explicit and evidence-based:
1. preserve and harden the existing SQLite adapter for embedded/local installs;
2. implement and test a PostgreSQL adapter for customer-managed PostgreSQL;
3. add MySQL/MariaDB and provider-specific adapters where actual products require them;
4. keep Cloudflare D1 as an optional Cloudflare host adapter, not a global default.

Do not claim support for "any database". The installer must show a precise supported/unsupported matrix and refuse an unknown driver rather than silently provisioning an alternative database.

Database integration requirements:
- accept a connection profile and secret reference, never a raw password/private key committed to a manifest or source tree;
- keep privileged credentials in an OS secret store or the selected host's secret manager;
- use TLS and least-privilege database roles where supported;
- perform connectivity and permission checks before an install or upgrade;
- use app-owned, versioned migrations with a preview, backup precondition and explicit approval for production;
- never drop customer tables, delete records or rewrite existing schemas automatically;
- use namespaced tables or a documented schema boundary to avoid collisions with unrelated customer applications;
- make backup, restore and export behavior visible and customer-controlled;
- record migration version, result and recovery guidance without logging secrets or personal data.

Opoint owns and evolves the Opoint schema contract, but the customer owns the database service, account, billing, backup policy and data. OWeb consumes Opoint APIs and must not become a second writer against Opoint's private tables.

For a customer with an existing application database, the integration must be explicit. Opoint should not take over or modify unrelated tables. Where an existing schema is not compatible, use a reviewed mapping/adapter or an isolated Opoint-owned schema; do not guess the schema.

## 6. Distribution packaging contract

The planned versioned distribution manifest should declare:

- distribution ID, display name, semantic version and package digest;
- minimum and maximum compatible Engine API/runtime versions;
- supported CPU/OS/host targets and required host adapter;
- components and client channels included in the package;
- dependencies, such as OWeb requiring a compatible Opoint API;
- required Engine capabilities and optional product modules;
- database engines/versions and external provider capability requirements;
- secret *references/names* and configuration schema, never secret values;
- installation, health-check, upgrade, migration and rollback hooks;
- network exposure, domain, storage and permission requirements;
- SBOM, build provenance, signing identity and release channel.

The installer should validate the package and host first, display the exact resources/permissions it will use, verify database compatibility, and produce a non-mutating installation plan. Mutations require explicit customer approval. Updates must support staged rollout, health verification and a documented recovery path.

The initial strict `otya.distribution/v1` descriptor parser and `otya distribution check` CLI exist on the Engine draft branch. The schema is experimental and does not yet resolve dependencies, verify signed package artifacts, generate install plans or install products. The current `otya.deployment/v1` Cloudflare manifest is a separate provider-specific resource-planning format. Neither descriptor is a production installer or proof that customers must use D1.

## 7. Hosting and support responsibility

Otya provides the software packages, documentation, supported integration adapters and update/release process. The customer provides or selects the hosting environment and controls the associated billing and availability.

Otya can optionally help the customer deploy into an account they own after they explicitly authorize that action. Otya must not own the customer's domain, database, payment account or infrastructure by default.

If a customer chooses a provider such as Cloudflare, AWS or a managed database service, the product uses the corresponding adapter and the customer remains the account owner. If they choose a Linux server or an on-premises environment, the product uses the supported local host adapter and database driver.

## 8. Current implementation truth

The current Engine repository contains an experimental Rust core, CLI, SQLite adapter, small application SDK, Cloudflare Worker host example, deployment manifest/planner and read-only Cloudflare inventory adapter. The latest inspected CI for implementation revision `3c880c3` passed the stable Rust quality/tests and Rust 1.85 jobs, Android portable-core targets, WebAssembly portable-core compilation, and the headless Cloudflare Worker package/profile check.

These checks do not establish production readiness. The following remain incomplete or unverified:
- signed distribution package archives/verification, dependency resolution and customer installer (the initial descriptor parser/CLI exists on the draft branch);
- Opoint distribution packaging and end-to-end install;
- the initial OWeb static browser-workspace shell exists, but its authenticated Opoint API/session integration and complete workspace are not implemented;
- generic customer database adapter contract and PostgreSQL production adapter;
- production-safe migration preview/approval/backup/restore workflow;
- native Opoint desktop application and its installer;
- signed release artifacts, SBOM/provenance verification and update channel;
- real customer-owned infrastructure install and end-to-end tests.

The current Opoint and OWeb Cloudflare manifests are examples for a Cloudflare-specific resource contract only. They are not a universal install recipe, and their use of D1 must not force D1 on customers who already operate a supported database.

## 9. Immediate implementation sequence

1. Keep this product boundary and distribution model as the accepted architecture.
2. Add a versioned `otya.distribution/v1` manifest and strict parser, separate from provider-specific deployment manifests.
3. Add a provider-neutral database adapter interface and contract tests; preserve SQLite and implement PostgreSQL as the first server database adapter.
4. Define the Opoint package against that contract and make its migrations tenant-installation scoped and non-destructive.
5. Define OWeb as an Opoint API client distribution with compatibility checks and no direct primary-database access.
6. Build signed packaging, install preview, approval, staged update and recovery support.
7. Build and verify the Opoint desktop client only as a separately tracked product deliverable.

Do not enable production provisioning or automatic migrations until the installer, credential protection, customer approval, backups and recovery are implemented and tested.
