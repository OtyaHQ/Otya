# Otya Engine installation and product catalogue

**Status:** product model clarified; this document is the concise installation guide. See the linked architecture documents for security and acceptance details.

## 1. Who installs what?

- A business user installs or opens the **Opoint Android app** or visits the company's **OWeb browser workspace**. They do not install the Engine on their phone just to use Opoint.
- The customer/operator installs the headless **Otya Engine package** on the environment where the company's application will run.
- The operator installs the **Opoint distribution** on that Engine deployment and connects the company's selected database and provider accounts.
- A developer installs the Engine to build their own application, or embeds its core. That application may be unrelated to Opoint.

Opoint is one business-management system with Android and web clients. OWeb is also the web codebase for the Otya official portal: public website, developer area and Otya operator-console entry. It does not become a separate Opoint financial backend.

## 2. Does Otya host the Engine?

No. The Engine is a headless software component, not a hosted SaaS. Its source belongs in the Otya Engine GitHub repository; versioned binary archives belong in GitHub Releases. OWeb links to documentation and release downloads. The customer downloads the package and runs it on a supported local computer/server or in their selected provider runtime.

Otya may use its own Cloudflare account to host the official Otya OWeb portal and Otya-owned services. That account is separate from customer infrastructure. Customers connect their own Cloudflare/Supabase/AWS/database accounts from their own Engine installation.

The current Linux package workflow is an experimental CLI preview only. It does not yet install a persistent Engine server, Opoint API, customer console or production Opoint distribution.

## 3. Offline retail mode

The target fully local layout is:

```text
Retail shop / customer premises
  Local supported Linux PC or mini-server
    Otya Engine
      Opoint local API and modules
        Local Opoint database and files
  Android Opoint clients / OWeb clients on the store LAN
  Customer-controlled backups
```

It should require no Otya account, cloud database, Otya heartbeat or internet connection for local-only operations. Packages and dependencies are downloaded/verified beforehand or supplied through customer-controlled media.

A single till may use an embedded database such as SQLite once Opoint's schema, transaction, durability and recovery requirements have been tested. Several tills need a supported local client/server database (PostgreSQL is planned first); do not share one SQLite file across PCs on a network share.

Cash retail and stock operations can be designed for local use. Mobile-money, bill-pay, airtime, email, remote OTP, push and cloud sync require the relevant provider. Offline provider requests must never be falsely marked as settled.

## 4. What is already shipped in source?

The repository contains the headless Rust core, CLI, experimental SDK, Linux-specific SQLite key/value adapter, distribution manifest validator and read-only Cloudflare deployment inventory/planner. CI has passed the current Linux workspace, Rust 1.85, Android portable-core, WebAssembly and headless Worker checks.

This does not mean Opoint already runs offline on the Engine. Still required: local Engine service/supervisor, Opoint API integration, Opoint database schema, production database adapter, local identity bootstrap, offline client sync, signed releases, local install/update/recovery and real offline-store tests.

## 5. Product and capability catalogue

| Item | Role |
|---|---|
| Otya Engine | Generic runtime, SDK, CLI, host and database/provider adapters |
| Opoint | One business application and backend authority |
| Opoint Android | Android client for Opoint |
| OWeb | Browser client for Opoint and public Otya web portal codebase |
| Otya Developer area | Docs, SDKs, examples, distributions and download links within OWeb |
| Otya Operator Console | Private management of Otya-owned resources, separately authenticated |
| Customer Engine console | Local/customer-hosted management UI over that customer's Engine API |
| Opoint desktop app | Future separately packaged client; not the same thing as OWeb |

See [Unified Opoint, OWeb and Otya web architecture](UNIFIED_OPOINT_OWEB_ARCHITECTURE.md) and [Headless Engine packaging and offline retail](HEADLESS_ENGINE_PACKAGING_AND_OFFLINE_RETAIL.md).
