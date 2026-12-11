# Opoint and OWeb Customer-Owned Deployment Compatibility Audit

**Assessment date:** 2026-12-01  
**Status:** Initial repository audit complete; runtime/account verification and migration design remain open.  
**Related:** [Customer-Owned Cloudflare Deployment Architecture](CUSTOMER_OWNED_CLOUDFLARE_DEPLOYMENT.md), [Customer Management and Identity](CUSTOMER_MANAGEMENT_AND_IDENTITY.md), [ADR 0002](../decisions/0002-customer-owned-control-plane.md).

## Scope and method

Read-only inspection of the default branches of:
- [OtyaHQ/OPoint](https://github.com/OtyaHQ/OPoint)
- [OtyaHQ/OEnd](https://github.com/OtyaHQ/OEnd)
- [OtyaHQ/OWeb](https://github.com/OtyaHQ/OWeb)

This is a source/configuration audit, not a live Cloudflare, Firebase, Resend or Supabase account audit. No credentials were accessed, no production resources were changed, and no deployments or database migrations were run. This document intentionally excludes account IDs, secret names/values, private URLs and detailed production resource inventories.

## Findings

### 1. Opoint has separate API and dashboard paths

The canonical Opoint API is documented as a private Cloudflare Worker using Opoint-owned D1. The existing Otya ecosystem deployment reaches it through the Otya shared gateway and central identity service.

The production configuration keeps payment execution, provider execution and other sensitive feature flags disabled. This audit makes no claim that live provider transactions are enabled.

The repository also contains isolated staging and local-development configurations. These are useful foundations, but they do not yet demonstrate a customer-owned deployment.

### 2. The legacy root web dashboard still depends on Supabase and Prisma

The root Opoint app uses Next.js and includes:
- `@supabase/ssr` and `@supabase/supabase-js`.
- Prisma and a PostgreSQL datasource.
- Supabase Auth in middleware and login actions.
- A Supabase admin client for legacy staff invitations.
- Prisma-backed staff profiles, roles and audit records.

The current `requireStaff` path authenticates through Supabase and resolves a staff profile through Prisma. Staff invitation code creates a Supabase Auth user and a Prisma profile record. Removing these dependencies before replacing and testing the complete login, session, authorization, invitation and data-reconciliation flows would break the legacy dashboard.

A separate `dashboard/` app exists. Its current Cloudflare configuration is staging-only. Its documented rehearsal workflow builds and checks a temporary copy; it is not evidence of a production dashboard deployment.

**Decision:** migrate the app surface and its auth/data paths deliberately. Do not delete Supabase/Prisma based only on package declarations.

### 3. Existing Opoint identity is coupled to the Otya ecosystem

Opoint's existing internal deployment is reached through Otya's shared API gateway and identity service. Opoint performs company membership, role, branch and work-area authorization in its own backend. The shared identity service authenticates the person.

**Decision:** preserve this as the existing Otya ecosystem profile. The new standalone customer-owned profile must not depend on gateway or identity Worker service bindings in Otya's Cloudflare account. It gets customer-local identity by default and may use Otya ID only through an explicit, externally authenticated federation protocol. Do not convert the existing internal Opoint installation to local identity as part of the initial standalone deployment work.

### 4. Opoint's Firebase use is for the Android app, not the financial database

The Opoint Android setup guide describes Firebase Cloud Messaging, App Check, Crashlytics, Performance Monitoring and optional Analytics. It explicitly says Firestore and Firebase Storage are not the initial financial backend: D1 is the financial source of truth and R2 stores business documents/receipts.

The setup guide records that the Opoint Firebase project ID was not independently verified at the time the document was written. This audit did not inspect Firebase Console or server credentials.

**Decision:** customers must not create Firebase projects or upload Firebase service-account keys. Otya should operate the shared application push/integrity configuration for the Otya-distributed Android app, subject to a separate security/privacy and operational review. Push delivery is an Otya-managed optional service; the customer deployment and financial operations must not require it to be available.

### 5. Email and SMS responsibilities are currently split across Otya identity and communications services

Opoint's README and communication docs state:
- Opoint does not hold a Resend API key.
- Staff invitations and membership lifecycle emails are routed through Otya-managed identity/email services.
- Opoint phone-verification requests are gated by active Opoint company membership and forwarded to the Otya identity service.
- EgoSMS is the transport for the current identity-owned phone-verification flow.

**Decision:** the customer-owned profile must call Otya's managed email/push services using scoped service credentials if the customer chooses those features. Customer transactional/business SMS uses the customer's own SMS provider account and API key (for example, EgoSMS). Provider credentials stay in customer-controlled secrets. Otya's managed service outage may delay messaging but cannot change authoritative transaction state.

### 6. OWeb is not currently a deployable application repository

The `OtyaHQ/OWeb` repository default branch was empty at the time of inspection. OEnd's architecture documents describe website extraction as approved but not yet implemented, with website application code still in the existing Otya web/backend repository and OHub documentation/product content tracked separately.

**Decision:** before deploying OWeb to customers, resolve the OWeb-versus-OHub repository ownership/naming boundary and define the first OWeb application scope. Do not report OWeb as implemented or deployment-ready.

### 7. Current Opoint data model is a single-company product shape

Opoint's product gap and backend documentation describe a company operations application with multiple branches/outlets, company-scoped membership, branch permissions, staff, ledger and provider operations. The initial standalone deployment should preserve this product shape: one isolated customer installation per company, with multiple branches, rather than introducing a shared multi-company SaaS database.

The standalone profile still requires explicit data isolation, migration, backup and per-customer resource provisioning. This decision does not prove that all current modules are ready for commercial customer use.

## Compatibility matrix

| Capability | Existing Otya ecosystem profile | New standalone customer profile |
|---|---|---|
| Cloudflare account | Otya-controlled | Customer-controlled |
| Opoint API ingress | Otya shared gateway to private product API | Customer-account ingress/API Worker |
| Identity default | Otya shared identity | Customer-local identity |
| Optional identity | Existing shared identity integration | Optional Otya ID federation |
| Browser dashboard | Legacy Supabase/Prisma plus staging-only Cloudflare dashboard migration | Customer-hosted Cloudflare dashboard |
| Financial/business data | Opoint D1 | Customer's own D1 |
| Email | Otya-managed identity/email path | Otya-managed email API; optional customer provider |
| Native push | Otya-managed app push configuration | Otya-managed shared push service |
| Transactional SMS | Current Otya communications flow where approved | Customer's own SMS provider credentials |
| Source control | Otya GitHub repos/workflows | No customer GitHub account required |
| Updates | Otya internal release pipeline | Signed Otya artifacts via installer/release service |

## Required work before implementation changes

1. Preserve and test the current Otya ecosystem profile without changing its shared identity/gateway integration.
2. Define the versioned standalone deployment profile and API ingress in the customer's Cloudflare account.
3. Build a customer-local identity adapter and its migration/export behavior; keep Otya ID federation optional.
4. Complete the legacy dashboard inventory: determine what Supabase/Postgres data remains authoritative, what is duplicate/obsolete, and what needs reconciliation before removing dependencies.
5. Promote the new Opoint dashboard only after browser BFF, CSRF/Origin, session and company/branch authorization tests pass.
6. Define the Otya-managed email/push service API, tenant-scoped credentials, quotas, logs, opt-outs and failure behavior.
7. Make customer SMS configuration a write-only provider secret with sandbox validation before activation.
8. Define OWeb scope and resolve repository ownership before claiming a deployable OWeb application.
9. Test a fresh Cloudflare account with no GitHub or Firebase access, using a signed Otya artifact; verify install, upgrade, rollback, backup and export.

## Non-actions

This audit did not:
- Remove OID, OEnd, Supabase, Prisma, Firebase or Resend.
- Change production routes, domains, Worker configuration, databases or secrets.
- Enable payment or provider execution.
- Copy customer records, provider secrets or credentials.
- Claim that Opoint or OWeb is currently ready for independent customer deployment.
