# Otya installation kit and product catalogue

**Status:** product direction approved; installer, package verifier and customer-facing setup wizard remain implementation work.

## Product boundary correction

Opoint is one application with Android and OWeb clients. OWeb also contains the official Otya website, developer portal and authenticated owner/operator console; these are web areas with separate authorization scopes, not separate copies of Opoint. See [Product boundaries and offline operation](PRODUCT_BOUNDARIES_AND_OFFLINE.md).

## 1. What the Engine is

Otya Engine is a portable application runtime and application platform. It provides the common contracts and tools that let independently installed applications run, connect to customer-owned services, expose APIs, manage their own lifecycle and receive controlled upgrades.

It is **not** an operating system, a Windows/Linux replacement, a general desktop environment, a cloud-hosting company or a requirement that every end user install an Otya executable.

A useful comparison is a runtime plus a development/deployment kit:
- The operating system or provider host still manages the machine, kernel, hardware, network and base process environment.
- Otya Engine supplies application lifecycle, reusable APIs, permission boundaries, provider/database adapters, diagnostics, package validation and management.
- A product distribution supplies the actual user-facing application, domain rules, screens, API and database schema.
- The customer chooses and operates the infrastructure and data services for that installation.

The Engine core can be embedded into a product or installed with optional operator services. It must remain headless; a desktop management application is a separate interface over the same Engine management API.

## 2. Three audiences and their installation paths

### A. Customer using Opoint

The customer normally installs or opens the Opoint mobile application, then signs in to their own company's Opoint installation. They do not need to install the Engine on their phone just to use Opoint.

For a customer-owned deployment, the company's technical operator uses the Otya installation kit to install the Opoint distribution into the company's chosen host and connect the customer's database and provider accounts. Opoint owns its business logic and schema contract; the customer owns the database service, data, credentials, domain, backups and provider billing.

### B. Customer using OWeb in a browser

OWeb is the browser client of the same Opoint product used by the Android application. It is not a second business product or an additional distribution with a separate business database. Both clients call the same versioned Opoint API and use the same identity, company membership, permissions and business rules.

The OWeb codebase also powers the official Otya public website and developer portal. The Otya public pages and Otya owner console belong to the Otya-operated installation; they are not copied into a customer Opoint package and do not grant customer users access to the Otya owner's Cloudflare account.

A customer can deploy the OWeb browser client beside their own Opoint API and use it over their local network where that deployment profile is supported. The browser client must use a secure session/BFF boundary and must never connect directly to Opoint's private database.

### C. Developer or organization creating another application

The operator installs the Engine on a supported host or embeds the portable core in an application. They select a blank application template or a published distribution, then define their own application API, UI, database requirements and provider integrations.

The Engine can validate the selected adapters and prepare a deployment plan. The application owner supplies and controls the database and external provider accounts. Third-party applications do not inherit Opoint's data, identity or business rules by default.

## 3. Intended installer-kit experience

The intended product is a signed **Otya Engine Installation Kit**, not an operating-system installer. The future kit should provide the same underlying typed operations through a CLI, a desktop operator app and a customer-hosted browser console. These are interfaces to one local/customer-owned control plane, not three separate engines.

The first-run flow should be:

1. **Choose install mode.** Embedded library, local operator installation, customer server/cloud host, or an existing Engine installation.
2. **Check host support.** Verify operating system, CPU/ABI, runtime, disk, network and required host capabilities. Unsupported targets fail closed.
3. **Install or select Engine.** Verify the signed Engine artifact, its digest and Engine API version before activation.
4. **Choose a product and clients.** Select Opoint as one product. Enable its Android and/or OWeb browser client. The Otya public website, developer portal and owner console are Otya-operated web areas, not customer add-ons. A separate blank-app path is for developers.
5. **Choose the host and data providers.** The customer chooses the database, object storage, domain, email/SMS/payment integrations and other required services. The installer shows which are required, optional, unsupported or not yet implemented.
6. **Connect accounts securely.** Use the provider's supported OAuth or narrow-scope credential flow. Store credentials in the OS or host secret manager, never in a browser bundle, ordinary manifest or source repository.
7. **Run compatibility checks and show a plan.** Inspect the selected account and database, verify versions and permissions, show schema changes, data boundaries, requested scopes and cost/limit information where the provider supplies it.
8. **Customer reviews and approves.** A preview never authorizes a production mutation. Production migrations require verified backup/restore readiness and explicit approval.
9. **Install and verify.** Install package components, prepare the product-owned schema only after approval, configure secrets/bindings, run health checks and record a deployment receipt.
10. **Operate independently.** The customer's workload keeps serving requests when the installer or management laptop is closed. The customer can update, export, back up, restore or uninstall using the same control plane.

This is the target workflow. The present Engine CLI does not yet implement all these stages.

## 4. Database and provider selection rules

The installer must not claim that every database works with every distribution. Each distribution declares exact database engines, version ranges, features and migration requirements. The Engine reports whether the required adapter is shipped and tested.

For Opoint:
- PostgreSQL is the planned first customer-managed relational database adapter. A Supabase project may be usable through its PostgreSQL interface only after the Engine adapter and Opoint compatibility tests are complete.
- Cloudflare D1 remains an option for the existing Cloudflare profile and any separately tested customer Cloudflare deployment; it is not mandatory for all Opoint customers.
- SQLite can serve embedded/local use cases only where Opoint's concurrency, backup and reliability requirements are proven.
- MySQL/MariaDB require their own tested adapter and Opoint compatibility work.
- Firebase Firestore is a document database, not a drop-in PostgreSQL/D1 replacement for Opoint's financial and relational schema. It should only be offered if a separate Opoint data model and adapter are explicitly engineered and tested. Firebase services such as push or app integrity are separate provider capabilities, not the business system of record.

For other applications, the Engine should support additional provider adapters as independent optional packages. A provider being listed in a catalogue does not prove the provider API is available, authorized, suitable or reliable.

OWeb is represented as the browser-client component of the Opoint platform, not a separate customer product distribution. It has no direct database requirement and calls Opoint's authorized API. Otya's public site, owner console and developer portal are separately permissioned Otya-owned web areas and are not bundled into a customer Opoint distribution.

## 5. Independent installation and ownership

Every standalone customer company receives an isolated installation boundary. It has its own application runtime, identity configuration, provider credentials, database/schema boundary, domains, audit history, backups and update decisions. One customer's installation must not discover, query or share the records of another customer.

Otya provides software packages, signed releases, adapters, documentation and support. Otya does not automatically host customer workloads or aggregate business data into one Otya database. A customer may explicitly authorize assisted deployment into an account they own; that does not transfer account ownership to Otya.

The existing Otya-operated Opoint profile using Cloudflare/D1 and OEnd/OID must remain intact while the standalone profile is built and tested. It must not be converted by changing a manifest or environment variable alone.

## 6. Product catalogue: products, clients and modules

These categories should remain distinct:

| Type | What it is | Example |
|---|---|---|
| Product distribution | Complete installable application with its own domain rules and API | Opoint |
| Client application | A mobile or browser interface to one product | Opoint Android app and OWeb browser client; native computer client is future work |
| Product module | A feature area inside one product and its permission/data model | POS, inventory, staff, accounting, agency workflows |
| Developer template | A starting point for an independent application | Retail, booking, portal or API starter |
| Engine extension/provider adapter | Reusable integration or platform capability, not a complete business product | PostgreSQL, Cloudflare, payment, email, storage adapters |

The next sensible Otya product opportunities are:
- **Opoint vertical packs:** retail/POS, wholesale/distribution, mobile-money agency, service business, inventory/warehouse and accounting/reporting. Build these as modules when they share Opoint's identity, company/branch model and financial ledger; do not split each screen into a new product.
- **Opoint computer client:** a native or cross-platform desktop application for tills, back-office work and peripherals. It is not OWeb and must be tracked as its own client deliverable.
- **OWeb site templates:** public company website, catalogue, contact/booking entry and customer portal, all through Opoint API permissions.
- **Otya Studio (future):** a guided application builder that creates editable source, schemas, API contracts, tests and a distribution manifest. It must not be a magic black box that hides code, provider ownership or data migrations.
- **Independent third-party distributions:** developers can publish products on Otya Engine without depending on Opoint or Otya-hosted infrastructure.

Omy Play and OHub may be future/parallel ecosystem distributions or tools, but should not be pulled into the Engine core simply because they are Otya products. Their package boundaries and shared-service needs must be audited separately.

## 7. File and release naming

Use different names for different things:
- `.ot` should be reserved for a future Otya source-language file format, if/when that language is designed and implemented.
- `.otya.dist.toml` is the human-readable product distribution manifest.
- `.otya` is the intended signed distribution/package artifact.
- `.otya.toml` remains a TOML configuration/manifest file where its schema says so; it is not Otya source code.

A signed package should eventually contain the manifest, component artifacts, SHA-256 digest metadata, detached signature, SBOM, build provenance and migration metadata. The trusted installer must verify the signature against a trusted keyring before executing or activating any component.

## 8. What exists now versus what remains

The current source branch adds strict parsing and validation for `otya.distribution/v1`, example Opoint/OWeb distribution descriptors, tests and a CLI metadata-check command. The existing Cloudflare deployment work remains a separate experimental, read-only infrastructure planning slice.

Not yet implemented:
- cryptographic package signature verification and trusted key management;
- signed Engine/Opoint/OWeb release artifacts and an artifact registry/distribution endpoint;
- the real one-click setup wizard, desktop manager and customer-hosted console;
- a production-ready customer-owned PostgreSQL adapter and Opoint migration;
- Opoint's standalone customer-local identity profile;
- the versioned Opoint API and secure OWeb session/BFF integration;
- complete OWeb pages and its customer deployment package;
- Opoint computer/desktop client;
- customer-approved resource provisioning, secret injection, migration, backup, restore and rollback.

The distribution example digests and signatures in the repository are fixtures, not real release evidence. The current validator checks metadata format only; it does not cryptographically authenticate artifacts or install them.
