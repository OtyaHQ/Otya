# Headless Engine packaging and offline retail operation

**Status:** target architecture and first distribution/release plan. This is not a declaration that the current Engine is already a complete offline Opoint installation.

## 1. Do not host the Engine as an Otya SaaS

The Engine is a headless software component. It runs where the operator installs it:
- embedded in an application;
- as an optional local per-user service;
- as an operator-managed service on the customer's own Linux server/mini PC;
- through a supported cloud host adapter in an account owned by the operator.

It does not need a public Engine website or one central Engine server. Otya's website describes and distributes it; customers run it in their own environments.

## 2. Distribution channels

Recommended distribution responsibilities:

| Channel | Purpose | What it does not mean |
|---|---|---|
| OtyaHQ/Otya Git repository | Source, issues, contributions and CI | The customer's Engine is running on GitHub |
| GitHub Releases | Versioned Linux/Windows/macOS packages, checksums, notes and later verified signatures | GitHub hosts customer application traffic |
| OWeb developer portal | Product information, guides, examples and links to the release assets | The public site becomes the Engine runtime |
| crates.io (later) | Stable Rust library crates after APIs are reviewed | It is the user-facing Opoint installer |
| OS package managers (later) | Native install/update experience after each target is supported | Every OS can be claimed before CI and release testing |
| OCI/containers (optional) | Reproducible service packaging for server hosts | Containers are required for local/offline use |

GitHub Releases are the recommended initial channel for prebuilt Engine CLI packages because the Engine is headless and the repository already has Actions-based validation. The current repository has not yet published a production installer/release package.

## 3. What an operator installs

The future Engine kit should include separate artifacts:
- `otya`: headless CLI for install, configuration, diagnostics, packaging and management.
- `libotya_engine`: optional embedding library/SDK for product authors.
- a local supervisor/service only when the operator selects that mode;
- host adapters selected for the operating system/runtime;
- product packages such as Opoint distributed separately from the generic Engine.

Do not bundle Opoint's business modules into every Engine installation. The Engine remains generic. The Opoint distribution is installed only by people who choose Opoint.

## 4. Offline installation

A customer downloads the Engine and Opoint package once while connected, or receives verified release archives on customer-controlled media. Installation and local use must not require a login to Otya, a continuous network connection, cloudflare.com, GitHub or any Otya-owned service.

For a fully offline install:
1. Obtain the approved package archive, checksum, signature/provenance and dependency bundle.
2. Verify the artifact locally before installation.
3. Install the Engine on a supported Linux x86_64 host (additional hosts are enabled only when validated).
4. Install the Opoint product package, its local API and the selected local database adapter.
5. Bootstrap the first local administrator on that installation.
6. Configure the store/company, branches, staff, roles, products and opening balances through Opoint's authorized workflow.
7. Run a local health check and verify a restore from a customer-owned backup.
8. Operate over local storage and LAN. Internet connections remain disabled unless the customer deliberately configures external provider or sync features.

There must be no hidden remote license check, tracking call, telemetry heartbeat or dependency on an Otya-hosted identity service in the offline profile. If the business later chooses a licence entitlement model, offline activation and expiry behavior must be explicit and documented before release.

## 5. Correct local database topology

- A single workstation/till may use a local embedded SQLite database if the Opoint relational schema, transactions, durability, concurrent access and backup/restore are tested.
- Multiple tills or devices should connect to one local store server running a supported client/server database (PostgreSQL is the first planned candidate). Do not share an SQLite database file across computers via SMB/NFS.
- Multiple store locations require separate local authorities or a carefully designed multi-site sync protocol. Never resolve conflicting financial postings by silently taking the last write.

The current Engine SQLite adapter stores bounded namespaced key/value data. It is **not** a production Opoint POS or financial schema. PostgreSQL support in the Engine and Opoint integration are still planned.

## 6. What works offline and what requires a provider

Potentially local/offline after the application layer is implemented:
- opening shifts and cash tills;
- local product and price lookup;
- cash sales, stock movements and receipts;
- locally available staff/role checks;
- audit and reports over data stored on that installation.

Provider-dependent while disconnected:
- MTN MoMo and Airtel Money transactions;
- bill payment, airtime or external payment orchestration;
- remote OTP, email and push delivery;
- cloud backups, cloud sync and remote account federation.

Do not display provider-dependent operations as completed while offline. Queue only the operations whose semantics are explicitly designed for retry/reconciliation. Keep unknown outcomes visible until an authoritative status is obtained.

## 7. Release and recovery requirements

Before a package is promoted beyond experimental:
- supported OS/CPU matrix is built and run through CI;
- SHA-256 checksums and cryptographic signatures/provenance are verified by the installer;
- SBOM and dependency policy are published;
- installation, upgrade, rollback and uninstall are tested in disposable environments;
- backup/restore and data export are demonstrated;
- no credentials are stored in package manifests, web configuration or browser storage;
- offline installation and operation are tested with the network physically disabled;
- the Opoint financial invariant, idempotency and recovery suites pass.

The Engine CLI and package metadata validator exist, but signature verification, release installers, long-running service mode, customer installation wizard and Opoint offline application are not yet complete.
