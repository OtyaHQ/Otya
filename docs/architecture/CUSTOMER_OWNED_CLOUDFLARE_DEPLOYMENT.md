# Customer-Owned Cloudflare Deployment Architecture

Status: Approved architecture decision; implementation not yet complete.
Decision record: [ADR 0002 — Customer-Owned Control Plane](../decisions/0002-customer-owned-control-plane.md)
Initial compatibility findings: [Opoint and OWeb Deployment Compatibility Audit](OPoint_OWeb_DEPLOYMENT_COMPATIBILITY_AUDIT.md)

## Decision

Otya Engine is the installable foundation. Opoint and OWeb are applications distributed by Otya and deployed into infrastructure owned by each customer. The default customer deployment must not require a customer GitHub account, Firebase project, or Otya-hosted application runtime.

Each customer connects their own Cloudflare account. Otya Engine provisions and manages the resources required by the selected applications in that account, subject to explicit authorization, account capabilities, product availability, quotas, and plan limits. Customers pay Cloudflare and third-party providers directly where applicable.

The supported management experience has both:
- A local desktop application and CLI, backed by the same Otya Engine control-plane services.
- A web management dashboard deployed into the customer's own Cloudflare account.

Customer identity is independent by default in the standalone customer-owned profile. Otya ID federation is optional and must not be a hard dependency for core application operation. The existing internal Otya ecosystem profile retains its current OID integration until a separately reviewed migration is approved.

## Deployment profiles

Two versioned deployment profiles must coexist.

### Otya ecosystem profile

This preserves the current Otya-operated deployment and its existing OEnd/OID integration, domains, sessions, data stores and release controls. Do not remove OID, OEnd, Supabase/Prisma legacy dashboard behavior, or existing communications bindings as part of introducing customer-owned deployment. Any internal profile migration must be separately planned, tested and approved.

### Customer-owned standalone profile

This is the new installation for an independent customer. Opoint and/or OWeb are deployed into that customer's Cloudflare account. The installation must not depend on private OEnd/OID Worker service bindings or any resources in Otya's Cloudflare account.

Customer-local identity is the default. Optional Otya ID integration uses a documented, internet-facing standards-based federation protocol such as OIDC; never assume Cloudflare Service Bindings can cross account boundaries. Otya-managed services, such as email, software distribution and optional push delivery, use separately authenticated service APIs with scoped tenant credentials.

The initial customer-owned Opoint deployment is one isolated Opoint instance for one customer company, supporting that company's branches and staff. It is not a shared Otya-hosted multi-customer database. A shared multi-company service is a separate future product decision and is not implied by this architecture.

## Product boundaries

- Otya Engine: local installer, runtime, application/package manager, Cloudflare provider, deployment planner, provisioning executor, secrets interface, migrations, health checks, audit trail, upgrades and recovery.
- Opoint: customer business application and management UI. Its business data, financial ledger, company, branches, staff memberships, and application runtime live in the customer's deployment.
- OWeb: customer website and web-application builder/management UI. Its projects, assets, configuration and runtime live in the customer's deployment.
- Otya-managed services: optional central services for signed software releases, artifact distribution, product documentation, optional entitlements, Otya ID federation, managed email and push delivery. These must not be required for core customer operations unless a feature explicitly depends on them.

## Ownership model

The customer owns and controls their Cloudflare account, zones, Workers, D1 databases, R2 buckets, KV namespaces, Queues, Durable Objects, secrets, domains, DNS, logs, backups and billing. Otya software receives only the permissions needed to provision and operate the selected product.

The customer owns their external provider accounts and contracts. Payment gateways, mobile-money services, banking APIs, SMS aggregators and other regulated or commercial APIs require customer-provided credentials and approvals.

Otya must never collect provider passwords or mobile-money PINs. Credentials must be entered through a protected management flow and stored as Worker secrets or another approved secret store, never in source code, browser storage, plaintext configuration, or ordinary application tables.

## Management-plane separation

The local desktop application and CLI are the infrastructure control plane. They authenticate to the customer's Cloudflare account, inspect resources, generate plans, apply approved changes, deploy signed artifacts, run migrations and verify deployments.

The web dashboard is the application management plane. It is deployed in the customer's Cloudflare account and manages Opoint/OWeb business configuration through authenticated application APIs. It must not contain Cloudflare account API tokens or provider master credentials in browser code.

The local control plane and customer-hosted application plane communicate only through documented, authenticated interfaces. A customer can use the hosted application dashboard without keeping the desktop application open. Infrastructure changes that require Cloudflare account permissions are performed by the local engine/CLI or a separately approved, customer-controlled agent—not by an unrestricted browser session.

Customer-owned deployments must use resources and service bindings within the customer's own Cloudflare account. Calls to Otya-managed services use authenticated HTTPS APIs and scoped tenant credentials; no architecture step may assume an Otya-account Worker is directly reachable using a customer-account Service Binding.

## Provisioning lifecycle

1. Install Otya Engine and select Opoint, OWeb, or both.
2. Select the explicit deployment profile. New external installations use the customer-owned standalone profile.
3. Connect the customer's Cloudflare account using an approved OAuth flow where available, or a narrowly scoped customer-created API token.
4. Inspect account identity, permissions, existing resources, quotas and product availability.
5. Generate a declarative deployment plan from versioned Otya manifests.
6. Display the complete plan, required permissions, resource names, expected costs where known, and destructive changes for customer approval.
7. Provision resources idempotently. Re-running must reconcile existing resources rather than create duplicates.
8. Deploy signed application artifacts, apply reviewed database migrations, configure bindings and inject secrets.
9. Run smoke tests, health checks, permission checks and integration checks.
10. Activate the application only after required checks pass; clearly mark optional integrations as unconfigured or degraded.
11. Record an auditable deployment receipt and support rollback of code/configuration where safe.

## Infrastructure provider contract

Cloudflare is the first supported provider, implemented behind a provider interface so other infrastructure providers can be added without coupling application logic to Cloudflare APIs.

The Cloudflare provider should support only the resource types required by the selected application release. Likely building blocks include Workers with Static Assets, D1, R2, KV, Queues, Durable Objects, Workflows, custom domains/DNS and observability. The exact resource graph must be generated from each app manifest, not provisioned wholesale.

MCP may be used as an optional operator/AI interface. It must not be the sole provisioning mechanism. Deterministic, typed provider operations, schema validation, idempotency, retries, state reconciliation and audit logging are mandatory. MCP tool output is untrusted input and must never authorize destructive operations by itself.

## Application data and identity boundaries

Opoint remains authoritative for company membership, branch access, roles, financial records, ledger, inventory and provider transactions. No customer's business data is copied into a central Otya database for routine operation.

OWeb owns its site/project configuration and content within the customer's deployment. The Opoint business dashboard and the OWeb website builder are separate product surfaces; do not conflate the Opoint staff/finance workspace with the public website builder.

For the standalone customer-owned profile, each deployment has an independent identity authority by default. The initial local identity mode must support secure account creation, authentication, recovery, sessions, MFA/passkeys where supported, organization membership and role-based access. Opoint and OWeb may share a customer-local identity service when deployed as one suite, but neither product may require Otya ID to operate.

Otya ID is an optional federation/SSO adapter. Disabling or disconnecting Otya ID must not erase customer-local accounts or prevent a tenant administrator from using the configured local recovery path. Existing OID integration in the Otya ecosystem profile must be preserved until an explicit, verified migration is complete.

## Communications

Separate platform communications from customer business communications.

- Otya provides managed platform email and product/system notifications through Otya-controlled delivery infrastructure. Customers do not create a Resend account or supply an email API key for the default setup.
- Otya provides native mobile push delivery for the Opoint application through Otya-controlled push infrastructure. Where FCM is used, the Firebase/Google project and server credentials are owned and operated by Otya; customers do not create Firebase projects or manage FCM service-account keys. This is an Otya-managed service dependency for push delivery, not the customer business-data store.
- Customer business emails may use the Otya-managed sender by default, with domain verification and an optional customer-owned email provider when the customer needs its own sender identity.
- Transactional SMS for customer business workflows uses a customer-selected provider (for example, EgoSMS) and customer-supplied API key. Otya does not pay or hold customer SMS provider credentials by default.
- Optional Otya system/security SMS, if introduced, is a separately scoped managed service and must not silently be used for customer business transactions.
- Browser push should use a standards-based Web Push integration where supported; its keys and subscriptions must be scoped to the customer's deployment.
- A notification is never proof of payment or transaction completion. The application must read authoritative transaction state.

## Artifact distribution and source control

GitHub remains an Otya developer source, review and CI platform. It is not a customer installation prerequisite.

Otya publishes versioned, signed application and engine artifacts through an Otya-controlled release/distribution endpoint or registry. The local installer downloads and verifies artifacts without requiring the customer to create a GitHub account, fork a repository, configure GitHub Actions or share source-control credentials.

The artifact contract must include package identity, version, target/runtime compatibility, cryptographic signature, provenance, digest, required resources and upgrade/migration metadata.

## Security requirements

- OAuth authorization code with PKCE where supported; otherwise narrowly scoped, customer-created API tokens.
- Least privilege, explicit account selection, token encryption at rest, rotation, revocation and no frontend exposure.
- Store local Cloudflare credentials in the operating system credential store or an equivalent protected secret store; do not write tokens to source-controlled files or general logs.
- Separate development, staging and production resources and credentials.
- Customer approval before destructive actions, domain changes, production migrations or resource deletion.
- Signed releases, artifact provenance, dependency scanning and reproducible build metadata.
- Tenant isolation and server-side authorization on every business-data request.
- Redacted logs; never log secrets, PINs, OTPs or full sensitive provider payloads.
- Backup/restore procedures and documented data export/deletion.
- Complete audit events for authorization, provisioning, secret changes, deployment, migration and recovery.

## Operational requirements

The engine must support plan/apply/diff, dry-run, resumable provisioning, idempotent retries, drift detection, resource inventory, health checks, deployment history, safe upgrades, migration status, backups, export, uninstall and recovery. Uninstall must default to preserving customer data and require explicit confirmation for deletion.

Cloudflare account limits, paid features, regional availability, pricing and API permissions must be checked at runtime and documented per release. Otya must not promise zero hosting cost or universal availability.

## Migration from current ecosystem assumptions

Audit Opoint's existing assumptions about the shared OEnd/API gateway, OID, Firebase, Resend and Cloudflare resources. Classify each capability as customer-local and deployed into the customer's account; an Otya-managed optional service; a customer-selected third-party integration; or a platform capability that is not required for this deployment profile.

Do not silently break existing Otya-operated deployments. The ecosystem and customer-owned standalone profiles must be independently deployable, testable and versioned. Migrate existing installations only through explicit compatibility stages with data backup, rollback and user identity safeguards.

## Acceptance criteria

A release is not complete until:
- A clean customer Cloudflare account can be connected without the customer creating a GitHub account, Firebase project, Resend account or email provider account.
- Both desktop/CLI and customer-hosted web management experiences are available and documented.
- The engine can produce and apply a reviewed, repeatable plan.
- Opoint and OWeb deploy into that account with required resources and bindings verified.
- The standalone customer profile works without OEnd or OID service bindings.
- Customer secrets can be added without exposing them to browser code or ordinary database tables.
- Local customer identity works without Otya ID; optional Otya ID federation can be enabled and disabled safely.
- Otya-managed email and native push work without customer-created provider accounts; customer transactional SMS works after the customer supplies their own SMS API credentials.
- Provider sandbox tests pass and optional integrations are clearly reported.
- Updates are signed and idempotent; revoke/disconnect works.
- Customer data remains exportable and recoverable.
- Core application operations continue when Otya's optional central services are unavailable.

## Resolved implementation decisions

1. Management access: both customer-hosted web dashboard and local desktop/CLI. The desktop and CLI share one engine control plane.
2. Cloudflare connection: use OAuth with PKCE where the supported Cloudflare authorization model permits it; support narrowly scoped customer-created API tokens as a documented alternative. Do not request a Global API Key.
3. Identity: customer-local identity is the default for new standalone customer deployments. Otya ID federation is optional. Preserve the existing Otya ecosystem OID profile and migration/compatibility path.
4. Communications: Otya manages platform email and mobile push; customers provide SMS provider credentials for transactional/business SMS. Email and push are optional-service dependencies, not transaction authority.
5. Resource graph: generated per app and release manifest, not a blanket installation of every Cloudflare product.
6. Tenant shape: one isolated Opoint deployment per customer company initially, with multiple branches supported; shared hosted multi-company SaaS is not implied.
7. Distribution: signed Otya releases; GitHub accounts and workflows are not customer prerequisites.
