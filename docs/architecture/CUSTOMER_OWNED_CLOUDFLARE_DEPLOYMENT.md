# Customer-Owned Cloudflare Deployment Architecture

Status: approved architecture direction; implementation is incremental and not production-ready.

## Decision

Otya Engine is the independently installable foundation. Opoint and OWeb are applications distributed by Otya and deployable into infrastructure owned by each customer. The customer-owned profile must not require a customer GitHub account, Firebase project, or Otya-hosted application runtime.

Each customer connects their own Cloudflare account. Otya Engine provisions and manages only the resources required by the selected application release, subject to explicit authorization, account capabilities, quotas, product availability, and plan limits. Customers pay Cloudflare and third-party providers directly where applicable.

The existing Otya-operated Opoint deployment remains a separate supported profile until a deliberate migration is designed, tested, and approved. The new customer-owned profile must not silently alter existing OEnd/OID integrations or customer production data.

## Product boundaries

- **Otya Engine:** local/desktop installer, mobile-friendly web control surface, runtime, application/package manager, Cloudflare provider, deployment planner, provisioning executor, secrets interface, migrations, health checks, audit trail, upgrades and recovery.
- **Opoint:** customer business application and management UI. In customer-owned mode, its business data, financial ledger, company records and application runtime live in the customer's deployment.
- **OWeb:** customer website and web-application builder/management UI. Its projects, assets, configuration and runtime live in the customer's deployment.
- **Otya-managed services:** optional central services for software releases, signed update metadata, product documentation, optional entitlements, and Otya-operated email/SMS services. These must not be required for core customer operations unless a feature explicitly depends on them.

## Management access and identity decisions

- Both management interfaces are supported: a mobile-friendly web console and a desktop/CLI management interface.
- A customer must be able to start onboarding from a phone browser. A local computer, GitHub account and Firebase project are not prerequisites for the customer-owned Cloudflare path.
- The first browser-based Cloudflare authorization flow will use OAuth Authorization Code with PKCE for a public client, subject to the required Cloudflare OAuth client registration and scopes. A scoped customer-created API token may be supported as an explicitly documented alternative during development; Global API Keys are prohibited.
- Customer-local identity is the default for customer-owned deployments. Otya ID federation is optional and must not be a runtime dependency for core business operations.
- The management console is deployed into the customer's Cloudflare account after bootstrap. The initial onboarding UI must be distributed as part of Otya's signed installer/package and must not require Otya to host customer dashboards.

## Provisioning lifecycle

1. Install Otya Engine or open the signed mobile-friendly bootstrap console distributed with it; select Opoint, OWeb, or both.
2. Connect the customer's Cloudflare account using an approved OAuth flow or a narrowly scoped, customer-created API token.
3. Inspect account identity, permissions, existing resources, quotas and product availability.
4. Generate a declarative deployment plan from versioned Otya manifests.
5. Display the complete plan, requested permissions, resource names, known costs/plan requirements, and destructive changes for customer approval.
6. Provision resources idempotently. Re-running must reconcile existing resources rather than create duplicates.
7. Deploy signed application artifacts, apply reviewed database migrations, configure bindings and inject secrets.
8. Run smoke tests, health checks, permission checks and integration checks.
9. Activate the application only after required checks pass; clearly mark optional integrations as unconfigured or degraded.
10. Record an auditable deployment receipt and support rollback of code/configuration where safe.

## Infrastructure provider contract

Cloudflare is the first supported provider, implemented behind a provider interface so other infrastructure providers can be added without coupling application logic to Cloudflare APIs.

The resource graph is application- and release-specific. Candidate building blocks include Workers with Static Assets, D1, R2, KV, Queues, Durable Objects, Workflows, custom domains/DNS and observability. The engine must not provision every possible service by default.

MCP may be used as an optional operator/AI interface. It must not be the sole provisioning mechanism. Deterministic, typed provider operations, schema validation, idempotency, retries, state reconciliation and audit logging are mandatory. MCP tool output is untrusted input and must never authorize destructive operations by itself.

## Application data and identity boundaries

Opoint remains authoritative for company membership, branch access, roles, financial records, ledger, inventory and provider transactions. No customer's business data is copied into a central Otya database for routine operation.

OWeb owns its site/project configuration and content within the customer's deployment.

Customer-local identity and optional Otya ID federation must be implemented through explicit, versioned adapters. The existing Opoint OID integration remains in place for the current Otya-operated profile until a separate compatibility migration is approved.

## Communications

Separate platform communications from customer business communications.

- Otya may provide centrally managed product-release notices, account/security notices and optional email delivery as a managed service.
- Customer business emails may use an Otya-managed relay or a customer-owned provider, with sender/domain verification and clear delivery ownership.
- Transactional SMS, OTP and business alerts should use customer-selected providers (for example, an approved EgoSMS account) and customer-supplied credentials.
- Push notifications must not require a customer Firebase project by default. Evaluate Web Push and platform-native push delivery separately; native mobile push may still require platform vendor credentials or an Otya-operated delivery service.
- A notification is never proof of payment or transaction completion. The application must read authoritative transaction state.

## Security requirements

- OAuth Authorization Code with PKCE for public browser, desktop and mobile clients where supported; otherwise narrowly scoped customer-created API tokens.
- Least privilege, explicit account selection, token encryption at rest, rotation, revocation and no frontend exposure.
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

## Initial implementation status

The first Otya Engine deployment foundation is being implemented as a Rust workspace. The first slice is intentionally offline and non-destructive:

- Versioned manifest parsing and validation.
- Resource and binding reference validation.
- An inventory-based plan/diff model.
- A CLI to validate manifests and emit a JSON deployment plan.
- Tests for invalid manifests, idempotent matches, duplicate inventory conflicts and production approval flags.

This slice does **not** yet authenticate to Cloudflare, create resources, deploy Workers, inject secrets, run database migrations or apply plans. Those capabilities remain separate implementation gates and must be tested against a dedicated Cloudflare test account before production use.

## Migration from current ecosystem assumptions

Audit Opoint's existing assumptions about the shared OEnd/API gateway, OID, Firebase, Resend and Cloudflare resources. Classify each capability as customer-local and deployed into the customer's account; an Otya-managed optional service; a customer-selected third-party integration; or a platform capability that is not required for this deployment profile.

Do not silently break existing Otya-operated deployments. Introduce a versioned customer-owned deployment profile and migrate through explicit compatibility stages.

## Acceptance criteria

A release is not complete until a clean customer Cloudflare account can be connected without GitHub or Firebase setup; the engine can produce and apply a reviewed plan; Opoint and OWeb deploy into that account; required resources and bindings are verified; customer secrets can be added without exposing them; provider sandbox tests pass; updates are idempotent; revoke/disconnect works; customer data remains exportable; and the core application continues operating when Otya's optional central services are unavailable.
