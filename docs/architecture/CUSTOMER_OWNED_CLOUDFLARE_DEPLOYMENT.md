# Customer-Owned Cloudflare Deployment Architecture

Status: Approved architecture decision; implementation not yet complete.
Decision record: [ADR 0002 — Customer-Owned Control Plane](../decisions/0002-customer-owned-control-plane.md)

## Decision

Otya Engine is the installable foundation. Opoint and OWeb are applications distributed by Otya and deployed into infrastructure owned by each customer. The default customer deployment must not require a customer GitHub account, Firebase project, or Otya-hosted application runtime.

Each customer connects their own Cloudflare account. Otya Engine provisions and manages the resources required by the selected applications in that account, subject to explicit authorization, account capabilities, product availability, quotas, and plan limits. Customers pay Cloudflare and third-party providers directly where applicable.

The supported management experience has both:
- A local desktop application and CLI, backed by the same Otya Engine control-plane services.
- A web management dashboard deployed into the customer's own Cloudflare account.

Customer identity is independent by default. Otya ID federation is optional and must not be a hard dependency for core application operation.

## Product boundaries

- Otya Engine: local installer, runtime, application/package manager, Cloudflare provider, deployment planner, provisioning executor, secrets interface, migrations, health checks, audit trail, upgrades and recovery.
- Opoint: customer business application and management UI. Its business data, financial ledger, tenant records, and application runtime live in the customer's deployment.
- OWeb: customer website and web-application builder/management UI. Its projects, assets, configuration and runtime live in the customer's deployment.
- Otya-managed services: optional central services for software releases, signed update metadata, product documentation, optional entitlements, and Otya-operated email/SMS services. These must not be required for core customer operations unless a feature explicitly depends on them.

## Ownership model

The customer owns and controls their Cloudflare account, zones, Workers, D1 databases, R2 buckets, KV namespaces, Queues, Durable Objects, secrets, domains, DNS, logs, backups and billing. Otya software receives only the permissions needed to provision and operate the selected product.

The customer owns their external provider accounts and contracts. Payment gateways, mobile-money services, banking APIs, SMS aggregators and other regulated or commercial APIs require customer-provided credentials and approvals.

Otya must never collect provider passwords or mobile-money PINs. Credentials must be entered through a protected management flow and stored as Worker secrets or another approved secret store, never in source code, browser storage, plaintext configuration, or ordinary application tables.

## Management-plane separation

The local desktop application and CLI are the infrastructure control plane. They authenticate to the customer's Cloudflare account, inspect resources, generate plans, apply approved changes, deploy signed artifacts, run migrations and verify deployments.

The web dashboard is the application management plane. It is deployed in the customer's Cloudflare account and manages Opoint/OWeb business configuration through authenticated application APIs. It must not contain Cloudflare account API tokens or provider master credentials in browser code.

The local control plane and customer-hosted application plane communicate only through documented, authenticated interfaces. A customer can use the hosted application dashboard without keeping the desktop application open. Infrastructure changes that require Cloudflare account permissions are performed by the local engine/CLI or a separately approved, customer-controlled agent—not by an unrestricted browser session.

## Provisioning lifecycle

1. Install Otya Engine and select Opoint, OWeb, or both.
2. Connect the customer's Cloudflare account using an approved OAuth flow where available, or a narrowly scoped customer-created API token.
3. Inspect account identity, permissions, existing resources, quotas and product availability.
4. Generate a declarative deployment plan from versioned Otya manifests.
5. Display the complete plan, required permissions, resource names, expected costs where known, and destructive changes for customer approval.
6. Provision resources idempotently. Re-running must reconcile existing resources rather than create duplicates.
7. Deploy signed application artifacts, apply reviewed database migrations, configure bindings and inject secrets.
8. Run smoke tests, health checks, permission checks and integration checks.
9. Activate the application only after required checks pass; clearly mark optional integrations as unconfigured or degraded.
10. Record an auditable deployment receipt and support rollback of code/configuration where safe.

## Infrastructure provider contract

Cloudflare is the first supported provider, implemented behind a provider interface so other infrastructure providers can be added without coupling application logic to Cloudflare APIs.

The Cloudflare provider should support only the resource types required by the selected application release. Likely building blocks include Workers with Static Assets, D1, R2, KV, Queues, Durable Objects, Workflows, custom domains/DNS and observability. The exact resource graph must be generated from each app manifest, not provisioned wholesale.

MCP may be used as an optional operator/AI interface. It must not be the sole provisioning mechanism. Deterministic, typed provider operations, schema validation, idempotency, retries, state reconciliation and audit logging are mandatory. MCP tool output is untrusted input and must never authorize destructive operations by itself.

## Application data and identity boundaries

Opoint remains authoritative for company membership, branch access, roles, financial records, ledger, inventory and provider transactions. No customer's business data is copied into a central Otya database for routine operation.

OWeb owns its site/project configuration and content within the customer's deployment.

Each customer deployment has an independent identity authority by default. The initial local identity mode must support secure account creation, authentication, recovery, sessions, MFA/passkeys where supported, organization membership and role-based access. Opoint and OWeb may share a customer-local identity service when deployed as one suite, but neither product may require Otya ID to operate.

Otya ID is an optional federation/SSO adapter. Disabling or disconnecting Otya ID must not erase customer-local accounts or prevent a tenant administrator from using the configured local recovery path. Existing OID integration must be reviewed and migrated deliberately; it must not be removed by assumption. Existing installations must retain a compatibility path until a verified migration is complete.

## Communications

Separate platform communications from customer business communications.

- Otya may provide centrally managed product-release notices, account/security notices and optional email delivery as a managed service.
- Customer business emails may use an Otya-managed relay or a customer-owned provider, with sender/domain verification and clear delivery ownership.
- Transactional SMS, OTP and business alerts should use customer-selected providers (for example, an approved EgoSMS account) and customer-supplied credentials.
- Push notifications must not require a customer Firebase project by default. Evaluate Web Push and platform-native push delivery separately; native mobile push may still require platform vendor credentials or an Otya-operated delivery service.
- A notification is never proof of payment or transaction completion. The application must read authoritative transaction state.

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

Do not silently break existing Otya-operated deployments. Introduce a versioned customer-owned deployment profile and migrate through explicit compatibility stages.

## Acceptance criteria

A release is not complete until:
- A clean customer Cloudflare account can be connected without the customer creating a GitHub account or Firebase project.
- Both desktop/CLI and customer-hosted web management experiences are available and documented.
- The engine can produce and apply a reviewed, repeatable plan.
- Opoint and OWeb deploy into that account with required resources and bindings verified.
- Customer secrets can be added without exposing them to browser code or ordinary database tables.
- Local customer identity works without Otya ID; optional Otya ID federation can be enabled and disabled safely.
- Provider sandbox tests pass and optional integrations are clearly reported.
- Updates are signed and idempotent; revoke/disconnect works.
- Customer data remains exportable and recoverable.
- Core application operations continue when Otya's optional central services are unavailable.

## Resolved implementation decisions

1. Management access: both customer-hosted web dashboard and local desktop/CLI. The desktop and CLI share one engine control plane.
2. Cloudflare connection: use OAuth with PKCE where the supported Cloudflare authorization model permits it; support narrowly scoped customer-created API tokens as a documented alternative. Do not request a Global API Key.
3. Identity: customer-local identity is the default. Otya ID federation is optional. Preserve a migration/compatibility path for existing OID-dependent installations.
4. Communications: separate Otya platform messaging from customer transactional/business messaging. Customer-selected SMS/provider credentials remain customer-controlled.
5. Resource graph: generated per app and release manifest, not a blanket installation of every Cloudflare product.
