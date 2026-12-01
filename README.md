# Otya Engine

**A headless application runtime and installation toolkit. Your infrastructure. Your control.**

Otya Engine is a reusable software foundation that application developers or operators install into an environment they control. It is not Windows, Linux, Android, an operating system, a hosting company or a customer-facing application. It does not need a separate public Engine website or a central Otya-hosted runtime.

## What it is

The operating system or cloud provider still supplies the kernel, hardware access, process execution, networking and base host runtime. Otya Engine supplies reusable application contracts and tools above that layer:

- a portable Rust core and versioned APIs;
- an embeddable library and application SDK;
- a headless CLI for installation preparation, configuration, diagnostics and package management;
- optional local services and host adapters as they are implemented;
- security/capability boundaries and provider/database adapter contracts;
- distribution manifests, compatibility checks and deployment planning.

The Engine can be embedded in an app or installed as a local/customer-managed component. A website or desktop control surface is an optional client of the management API, not the Engine itself.

## One Opoint product, Android and web clients

Opoint is one business-management system. Its Android application and the OWeb browser workspace are two clients of the same Opoint API and data authority. They must share company membership, branch permissions, business rules, financial records and audit history.

OWeb is also the web entry point for the wider Otya ecosystem:
- official Otya public website and product information;
- developer portal for Engine docs, SDKs, examples and downloads;
- Otya operator-console entry for Otya-owned services;
- Opoint browser workspace for each configured customer Opoint installation.

These are separated by deployment mode, authentication boundary and authorization. The Otya Cloudflare account may host the Otya official website and Otya-owned services only. Customer installations use infrastructure and provider accounts controlled by each customer. Otya's Cloudflare token must never enter browser code or become a customer's default deployment credential.

See [Unified Opoint and OWeb architecture](docs/UNIFIED_OPOINT_OWEB_ARCHITECTURE.md).

## Where the Engine runs and how it is distributed

The Engine is **not hosted by Otya for customers**. It is packaged and downloaded, then runs in the host selected by its operator:
- locally on a supported Linux computer or store server;
- embedded in a host application;
- on a customer-controlled server;
- through an optional provider host adapter, in an account the customer owns.

The OtyaHQ/Otya repository is the source and engineering home. GitHub Releases are the planned canonical download channel for versioned binary packages. OWeb's developer portal will link to documentation and release assets; it does not run customer Engine processes. Stable Rust libraries may later be published to crates.io, and OS-native packages can be added as platform support is tested.

The new Linux x86_64 preview packaging script installs the `otya` CLI into a per-user directory without root or network access. A tag-triggered GitHub workflow can create an experimental prerelease. This is a **CLI package only**, not yet a complete local Engine service or Opoint installer. The package remains unsigned until cryptographic release signing and local verification are implemented.

See [Headless packaging and offline retail](docs/HEADLESS_ENGINE_PACKAGING_AND_OFFLINE_RETAIL.md).

## Offline retail direction

A retailer should be able to receive verified Engine and Opoint packages, install them on a local store computer or mini-server, and operate without Otya hosting, an Otya account, cloud database or continuous internet connection.

The expected topology is a local Engine host with Opoint API and product modules, a local database, Android/browser clients on the store LAN, and customer-controlled backups. A single workstation may eventually use SQLite after Opoint's relational schema and recovery tests pass. Multiple tills should use a supported local server database such as PostgreSQL, not a shared SQLite file on a network drive.

The offline Opoint application and data topology are **not complete today**. The existing Engine SQLite adapter stores bounded Engine key/value data; it is not Opoint's financial database. PostgreSQL adapter, local Opoint API hosting, local identity bootstrap, offline sync and reconciliation are still required. External mobile-money, bill-payment, email and remote OTP operations still require their respective providers and must not be falsely shown as settled when disconnected.

## What is implemented in this repository

- Rust workspace with platform-neutral core, CLI, SDK and optional Linux SQLite adapter.
- Strict local Engine configuration and Linux path/permission handling.
- Local SQLite key/value storage contract and adapter.
- Experimental application SDK, route contracts and example application.
- Versioned product distribution metadata (`otya.distribution/v1`) and Opoint/OWeb examples.
- Experimental Cloudflare provider adapter with read-only token/account/resource inspection and explicit incomplete-coverage handling.
- Non-destructive deployment planning; no automatic resource writes or destructive actions.
- Preview Linux x86_64 CLI packaging script and tag-triggered GitHub Release workflow.
- CI compilation for the supported Linux workspace, Android portable-core targets, WebAssembly and the headless Cloudflare Worker example.

## Not yet complete

- long-running local Engine supervisor/application server and customer management API;
- universal signed installer and cryptographic package verification;
- production database adapter contract and PostgreSQL implementation;
- offline Opoint server, business database schema, local identity and multi-device reconciliation;
- OWeb live Opoint API integration and secure browser login/session BFF;
- working Otya developer-account portal and operator console;
- desktop Opoint application;
- release-grade signing, SBOM/provenance verification, backup/restore and rollback across supported hosts.

The implementation status and acceptance gates are kept in [the Engine status register](docs/ENGINE_IMPLEMENTATION_STATUS.md). Do not use the experimental CLI package for production financial data or production infrastructure.

## Development and contribution

Rust is the Engine's core implementation language, not a restriction on application authors. Developers can use supported SDKs or the versioned HTTP contracts from other languages. Third-party products must remain independent: no Opoint business logic, customer database or Otya account is required by the generic Engine core.

Start with [the installation and product architecture](docs/UNIFIED_OPOINT_OWEB_ARCHITECTURE.md), [offline packaging design](docs/HEADLESS_ENGINE_PACKAGING_AND_OFFLINE_RETAIL.md), and the [roadmap](docs/ROADMAP.md).
