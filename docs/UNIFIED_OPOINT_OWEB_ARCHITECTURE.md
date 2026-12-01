# Unified Opoint, OWeb and Otya web architecture

**Status:** product direction clarified on 2026-12-01. Implementation is staged; this document supersedes earlier descriptions of OWeb as a separate business product.

## 1. One Opoint system, multiple clients

**Opoint is one business-management product.** The Android application and the browser experience are two clients of the same Opoint business system. They must share the same product API, company membership rules, branch permissions, financial invariants and audit model.

- **Opoint Android** is the Android application used by staff and business owners on phones/tablets.
- **OWeb** is the browser client for the same Opoint installation. It is used on computers and other browser-enabled devices. It is not a second business backend and must never create a second financial ledger.
- **Opoint API/backend** owns business rules, company/branch authorization, transactions, balances, inventory and audit records.
- A future native Opoint desktop client is a separate client deliverable. OWeb is the browser client; it is not that desktop executable.

OWeb may be a separately built and deployed web package, but that packaging boundary does not make it a separate business product. It is a web delivery surface for Opoint and a public web portal for the wider Otya project.

## 2. OWeb is also the official Otya web portal

The OWeb codebase is the web entry point for the Otya ecosystem. Its Otya deployment contains clearly separated web areas:

| Web area | Purpose | Authority |
|---|---|---|
| Public home and project pages | Official Otya website, products, ecosystem information and announcements | Public content only |
| Opoint product pages | Explain Opoint and link to its app/browser client | Public product content |
| Opoint browser workspace | Same Opoint business experience as Android, accessed through the customer installation | Opoint API and Opoint authorization |
| Developer portal | Engine docs, SDKs, examples, release downloads and developer onboarding | Otya release/docs services; public material can be static |
| Otya operator console | Administration of Otya-owned projects and infrastructure | Otya operator identity and server-side control plane |
| Customer Engine console | Local/customer-hosted installation management | That customer's local Engine control plane |

These are distinct applications/areas even if one OWeb repository builds their web assets. Public website sessions, Opoint customer sessions, developer identities and Otya operator sessions must not share implicit privileges or cookies.

The Otya public site can be hosted on infrastructure owned by Otya (the existing Otya Cloudflare account is an Otya-operated hosting choice). Customer Opoint/OWeb deployments remain customer-owned and must not be routed into a shared Otya customer database or shared Otya hosting pool by default.

## 3. Domains and routing model

The final domain layout may use separate subdomains or paths, but the authority boundaries must remain:

- `otya.site` / `www.otya.site`: Otya public website served by OWeb's Otya portal profile.
- `developers.otya.site` or `otya.site/developers`: documentation, SDKs, examples and package downloads.
- `console.otya.site` or `otya.site/console`: Otya's own operator/developer console. This is not a universal control plane for every customer.
- A customer's own OWeb domain: the browser client for that customer's Opoint installation, connected to that customer's Opoint API.
- The existing `opoint.otya.site` workspace can remain the current Otya-operated Opoint profile until a separate customer-owned deployment has passed its migration and security gates. Do not repoint it merely by editing OWeb public configuration.

The OWeb build supports two explicit public configuration profiles:
- `otya_portal`: Otya's public project website, developer entry and Otya operator-console entry.
- `opoint_workspace`: browser client configured for one specific customer Opoint API.

The static browser config contains public URLs and non-secret branding only. It never contains database credentials, API tokens, Cloudflare account tokens, private keys, payment credentials or session secrets.

## 4. Cloudflare account ownership

There are two different Cloudflare contexts:

### Otya's Cloudflare account

Otya may use its own Cloudflare account to host the Otya public OWeb portal and Otya-owned platform infrastructure. Its credentials are private operator credentials. They are kept in Otya's server-side/CI secret stores and are never embedded into OWeb JavaScript, HTML, public config or localStorage.

The Otya operator console may display and manage Otya-owned Cloudflare resources after authentication and server-side authorization. It must not expose the API token to the browser.

### Customer/developer Cloudflare accounts

A customer who chooses Cloudflare for their own Opoint installation connects their own Cloudflare account. The local Engine control plane should conduct account discovery, scoped permission checks and explicit resource planning. OAuth or a narrowly scoped token is stored in the local OS credential store or that customer's secret manager.

Otya's Cloudflare account is never the default deployment account for a customer. A customer must not need access to Otya's Cloudflare account or GitHub organization to install or operate Opoint.

The same principle applies to Supabase, Firebase, AWS, PostgreSQL and other providers: the customer connects and pays for the account they own. The Engine must not imply that configuring a public URL is equivalent to a verified provider connection.

## 5. Otya Engine is headless and has no required website

Otya Engine does not need its own end-user website, Android app or desktop shell. It is a reusable headless runtime/library plus CLI and optional local management services.

- The **source of truth** is the public/private Git repository selected for Engine development.
- **GitHub Releases** should be the canonical place for versioned binary archives, checksums, release notes and later signed provenance.
- OWeb's developer portal links to release downloads and documentation. It does not host the Engine's customer workloads.
- Stable Rust libraries may later be published separately to crates.io. The compiled CLI/runtime should be distributed as platform-specific release packages.
- OS-native package managers (apt/deb, rpm, Homebrew, winget) can be added when their targets are built, tested and maintained.
- A container/OCI package is an optional host format, not a requirement.
- A browser site or GitHub repository does not run the Engine for customers. The customer runs the downloaded package on their own supported host.

No public release package should be called production-ready until its platform build, package installation, upgrade, signature verification, SBOM/provenance and recovery behavior are tested. The current repository has an experimental CLI and runtime foundation; it does not yet contain a complete Opoint application server or universal installer.

## 6. Offline-first retail installation

For a retailer who wants no cloud hosting, the intended deployment is local:

```text
Retail store / customer premises
  Local Linux PC or small store server
    Otya Engine (headless local runtime/control service)
      Opoint local API and retail modules
        Local database + local document storage
  Android Opoint clients / browser clients on the store LAN
  Local backup device controlled by the customer
```

No internet connection is required for local retail operations once the Engine and Opoint packages, dependencies and database are installed. No Otya account, heartbeat or Otya-hosted database is required for local mode.

The database topology depends on workload:
- **One workstation / one till:** a local embedded database such as SQLite may be suitable after Opoint schema, durability, concurrency and recovery tests pass.
- **Several tills/devices on one store network:** use a single local server and a supported client/server database such as PostgreSQL. Do not have several PCs open one SQLite file over a network share.
- **Multiple locations:** each site may operate locally and exchange approved sync events with other sites or a customer-owned central host when connectivity is available. This requires a designed conflict/reconciliation protocol; it is not automatic replication.

A phone or browser client on the same LAN uses the local Opoint endpoint. When it is outside the LAN or disconnected, its offline behavior must be explicit: cached reads and queued drafts are not proof that a financial transaction was posted.

### Financial and provider boundaries while offline

Local cash retail operations can be designed to work offline. Provider-dependent actions such as mobile-money requests, bill payments, airtime, remote OTP delivery, email and cloud push require their respective external services. They must be disabled or shown as pending/unavailable when the provider cannot be reached.

A timeout or disconnected provider is never proof of success or failure. Opoint must reconcile the authoritative provider status before marking an external transaction settled. The offline queue must be idempotent, auditable and resistant to replay/duplicate posting.

## 7. What is implemented versus planned

Verified in the Engine branch:
- headless Rust core and CLI;
- secure per-user Linux path setup and local configuration;
- a limited SQLite key/value adapter for Engine-owned storage needs;
- an experimental application SDK and Cloudflare Worker host adapter;
- strict product distribution metadata and read-only Cloudflare inventory/planning;
- CI compilation for Linux workspace, Android portable-core targets, WebAssembly and headless Worker packaging.

Not yet implemented or not yet proven for Opoint:
- a long-running, production-ready local Engine application server/supervisor;
- Opoint running on the Engine as an installable local distribution;
- an Opoint relational schema adapter and tested PostgreSQL adapter;
- production offline transaction workflows, device sync and multi-till reconciliation;
- offline Opoint installation/updates with verified packages;
- secure local customer identity/session bootstrap for standalone Opoint;
- completed OWeb login/session BFF and live API integration;
- Otya developer accounts, Otya operator console and server-side Cloudflare account-management backend;
- cryptographic package signing/verification and supported platform release installers.

These boundaries are intentional. The local Engine SQLite key/value adapter is not an Opoint financial database and must never be described as one.

## 8. Migration and compatibility rule

Keep the current Otya-operated Opoint environment (Cloudflare Workers/D1, OEnd/OID and current provider bindings) working while the new local/customer-owned runtime is built in parallel. Do not move live customer data, alter production DNS, change identity providers or migrate financial records until the new path has tested backups, export/import, reconciliation, rollback and explicit approval.

OWeb must support separate Otya portal and customer Opoint workspace configuration without merging authentication, secrets or data between them.
