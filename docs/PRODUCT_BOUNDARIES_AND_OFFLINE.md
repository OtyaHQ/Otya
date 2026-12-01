# Otya product boundaries, Opoint/OWeb and offline operation

**Decision:** Opoint is one application platform. Opoint Android and OWeb are two clients of that same platform. OWeb is not a second business product and does not own a second copy of Opoint's business rules or database.

## One platform, multiple interfaces

- Opoint Android: mobile client for business owners and staff.
- OWeb: browser client for the same Opoint accounts, companies, branches, roles and business data.
- Opoint API and domain services: the authoritative business rules, permissions, ledger and data access shared by both clients.
- OWeb public Otya site: project information, product catalogue, documentation and downloads.
- OWeb operator console: authenticated management of the Otya owner's installation, projects and provider connections.
- OWeb developer portal: documentation, application registration, API access and release information.

These interfaces may share one web deployment and design system, but their sessions, audiences and permissions must remain separate. Public visitors, Opoint company users, third-party developers and Otya installation owners are different principals. A company administrator must never inherit the Otya owner role.

The official Otya website and owner console currently use the Otya owner's Cloudflare account. That is an explicitly owner-operated deployment, not a shared customer hosting model and not a reason to require customers to use Cloudflare. Customer-owned Opoint installations must use customer-owned accounts and services.

## Data and deployment boundaries

Opoint owns its business domain model, schema and migrations. Both Android and OWeb call the same versioned Opoint API. Neither client connects directly to the database.

Each independent customer installation has its own API/runtime, identity boundary, database, secrets, backups, domain and update lifecycle. One installation may support that customer's branches; unrelated customers do not share installations or databases.

Do not migrate production data, change live bindings, rotate production credentials or alter the current Otya Cloudflare deployment as part of this architecture work.

## What Otya Engine is

Otya Engine is a headless runtime, SDK/API and operator toolkit. It is not Windows, Linux, a desktop environment, a web hosting company or a mandatory end-user app. Linux, Windows, Android and cloud runtimes remain the hosts.

The Engine can be delivered as:
1. a minimal embeddable Rust library;
2. a headless CLI and local service installation kit for a computer or local server;
3. an optional customer-operated server/cloud installation;
4. host-specific adapters for environments such as Cloudflare Workers.

A headless Engine is operated using CLI, local management APIs and declarative configuration. A graphical console is an optional client, not part of the core binary. The OWeb owner console must call a secured control-plane API and must never expose Cloudflare API tokens to browser JavaScript.

## Where to distribute and where to run it

GitHub is the source repository, CI system and release-artifact distribution channel. GitHub does not run the Engine. The target is to publish versioned, signed Engine binaries, SDKs, checksums, signatures, SBOMs and installation instructions in GitHub Releases. OWeb's official Otya website can link to releases and display release information.

Customers download the package and run it on a computer, local server or cloud host they control. Otya does not automatically host their workload. The Engine itself does not need a separate consumer website or graphical application.

## Offline-first retail profile

Offline is a deployment profile, not a promise that every optional integration works without a network.

The intended local retail installation is:
- Engine runtime and Opoint API/domain services on a customer-owned PC or local server;
- durable local storage, initially SQLite for a single-device pilot;
- PostgreSQL for a multi-device LAN or larger deployment once its adapter and Opoint compatibility tests exist;
- Opoint Android and OWeb clients connecting to the local Opoint API over the LAN where supported;
- local authentication, business records, audit/idempotency and local backups;
- optional synchronization to a remote/customer-controlled endpoint only when explicitly configured.

When internet is unavailable, supported local sales, stock and other local operations should continue. Mobile-money authorization, card gateway calls, SMS/email delivery, remote backups, cloud APIs and updates require external services; the UI must mark them unavailable or safely queued. Never represent a payment as confirmed when the provider did not confirm it.

For multi-device operation, all devices should connect to one local Opoint API/database authority over the LAN. Do not let separate phones maintain independent authoritative ledgers and casually merge financial writes later. True disconnected multi-device transactions require append-only operation records, unique IDs, idempotency, explicit conflict policy and audited reconciliation.

## Database support must be honest

- SQLite: the Engine already has an adapter for local Engine state. This does not prove that Opoint's business schema, concurrent retail workloads or full recovery are production-ready.
- PostgreSQL: intended first customer-owned relational adapter; not yet shipped in this Engine slice.
- Supabase: potential PostgreSQL hosting option after the adapter and Opoint integration are tested. Supabase Auth, storage and other services are separate optional integrations.
- Cloudflare D1: current Otya-hosted profile option and possible customer-owned option after compatibility testing.
- Firebase Firestore: not a drop-in relational ledger database; it needs a separately engineered Opoint model and adapter.
- MySQL/MariaDB: future adapters with their own conformance tests.

The installer may offer only adapters implemented, tested and supported for the selected product version. The customer owns provider accounts, billing, credentials, data and backups.

## Target installation journey

Download package -> verify signature and digest -> host preflight -> choose local/offline or customer-hosted mode -> choose Opoint -> select a supported database -> configure LAN/domain and optional integrations -> preview schema and permission changes -> approve -> install -> verify health -> configure backups -> use Android and OWeb clients.

No current command performs that entire flow. The present Engine branch has a headless CLI, local path/config handling and a SQLite adapter, but no complete service supervisor, product package installer, signature verifier, Opoint local API deployment or signed release kit. Do not advertise the target workflow as already available.

## Build order

1. Keep Opoint as one distribution and model Android + OWeb as clients.
2. Implement the local Engine service/supervisor and safe offline installation path.
3. Build Opoint's API/domain layer so Android and OWeb share one authoritative API.
4. Implement and test Opoint's SQLite local profile, including backup/restore and transactional ledger behavior.
5. Implement PostgreSQL and the LAN retail profile.
6. Build OWeb routes for the Opoint browser client, public Otya site, developer portal and operator console with distinct authorization boundaries.
7. Add signed release packaging, trusted key verification, upgrade and rollback.
8. Add optional synchronization and external providers after conflict, idempotency and reconciliation are tested.

This is the corrected target architecture, not a claim that the remaining services are complete.
