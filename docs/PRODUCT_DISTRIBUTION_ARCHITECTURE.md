# Otya product and distribution architecture

**Status:** current product direction clarified on 2026-12-01. This document supersedes earlier wording that described OWeb as a separate business product.

## Product truth

- **Opoint is one business-management system.** It has an Android client and an OWeb browser client. Both use the same Opoint API, business rules, authorization and system of record.
- **OWeb is the shared web codebase and web delivery surface.** It serves the official Otya public website, the developer portal and Otya operator-console entry, as well as the browser workspace for Opoint. Those areas have separate authentication and authorization boundaries.
- **Otya Engine is a headless application runtime/library and installation toolkit.** It does not require its own application, public website, centralized server or hosting company.
- **Customer deployments are independent.** Each organization owns its host, database, identities, domains, secrets, backups and provider accounts. Otya supplies and updates software, not shared customer hosting.

## Runtime and product layering

```text
Customer's host / OS / provider runtime
        |
        v
Otya Engine (headless core + CLI + selected host adapters)
        |
        v
Opoint application server / API / product modules
        |
        +---- Opoint Android client
        |
        +---- OWeb browser client
```

The Otya public web portal is a separate OWeb deployment/profile:

```text
Otya-owned hosting (e.g. Otya Cloudflare account)
        |
        v
OWeb: Otya public site + developer portal + Otya operator entry
        |
        +---- public documentation/download links
        +---- authenticated Otya-owned operator services
```

The Otya-owned portal is not a shared customer runtime or customer database. A customer local Engine console runs locally or on that customer's host. Their Cloudflare credentials are stored only in their own protected control plane.

## OWeb deployment profiles

- `otya_portal`: official Otya public web site, product information, developer material and a private operator-console entry for Otya-owned resources.
- `opoint_workspace`: browser client for one customer-owned Opoint installation. It calls that customer's versioned Opoint API through a reviewed same-origin/BFF session boundary.

The two modes can share source and UI components, but they may not share browser tokens, cookies, business data, operator identity or provider credentials. The OWeb public config is non-secret metadata only.

## Otya Cloudflare account

Otya may host its own official website and internal Otya services on its Cloudflare account. Any token remains in protected server-side or CI secret storage. It is never shipped to OWeb JavaScript or given to customer installations.

A customer selecting Cloudflare connects the customer's own account from the local/customer-owned Engine control plane. The Engine must verify account selection and least-privilege permissions before any resource plan. The Otya account is never a customer's default.

## Headless Engine distribution

The Engine itself is not hosted as a SaaS. Its source lives in the Otya Engine repository, and its compiled packages are distributed through versioned GitHub Releases. OWeb can link to the packages and documentation. GitHub does not host the customer's runtime.

The first experimental package target is Linux x86_64 and currently packages the headless `otya` CLI only. It is not a full local Engine service or Opoint installer. The release workflow marks its releases as prereleases and warns that artifacts are unsigned. Cryptographic signing and local signature verification are required before production packages.

## Offline retail and customer hosting

A local retail installation is intended to place the Engine, Opoint API, database and files on a computer or small server operated by the retailer. Android and browser clients connect over the store LAN. The installation must not require Otya login, cloud hosting, background heartbeat or external provider access for local-only operations.

For one workstation, SQLite may be appropriate after Opoint schema and recovery tests. Multiple tills require a supported client/server database on a local host, with PostgreSQL the first planned adapter. Multiple sites require a designed sync and reconciliation protocol.

The Engine SQLite key/value adapter is not the Opoint relational/financial database. Local Opoint API hosting, identity bootstrap, the PostgreSQL adapter, offline transaction/sync flows and recovery tests remain incomplete.

External provider operations (mobile-money, bill payment, airtime, remote OTP, email, push and cloud sync) still require their providers. A disconnected operation must not be reported as settled until the authoritative service confirms it.

## Compatibility and migration

Keep the current Otya-operated Opoint deployment (Cloudflare Workers/D1, OEnd/OID and current bindings) intact while the customer-owned/offline deployment is implemented separately. Do not move production identity, business data, DNS, secrets or domains without a tested export/import, backup/restore, reconciliation, rollback and explicit change approval.

See:
- [Unified Opoint, OWeb and Otya web architecture](UNIFIED_OPOINT_OWEB_ARCHITECTURE.md)
- [Headless Engine packaging and offline retail](HEADLESS_ENGINE_PACKAGING_AND_OFFLINE_RETAIL.md)
- [Engine implementation status](ENGINE_IMPLEMENTATION_STATUS.md)
