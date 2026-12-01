# ADR 0002: Customer-Owned Control Plane and Independent Identity

- Status: Accepted
- Date: 2026-12-01
- Owners: Otya architecture
- Related: [Customer-Owned Cloudflare Deployment Architecture](../architecture/CUSTOMER_OWNED_CLOUDFLARE_DEPLOYMENT.md), [Customer Management and Identity Architecture](../architecture/CUSTOMER_MANAGEMENT_AND_IDENTITY.md)

## Context

Otya must provide useful business applications without becoming the customer's hosting provider. Customers should not need their own GitHub account or Firebase project to deploy Opoint or OWeb. They should own their infrastructure and third-party provider relationships, while Otya supplies the engine, applications, provisioning logic and optional managed services.

The management experience must be accessible to both technical and non-technical users. Existing Otya products may already depend on central identity or backend services, so the new model must preserve compatibility during migration.

## Decision

1. Otya Engine is the installable foundation. Opoint and OWeb are applications deployed into customer-owned infrastructure.
2. Cloudflare is the first supported infrastructure provider. The engine must use a provider abstraction to allow future providers without changing application business logic.
3. Customers receive both:
   - A local desktop application and CLI using one shared engine control plane.
   - A web management dashboard deployed in the customer's Cloudflare account.
4. The local engine performs account-level infrastructure operations. The customer-hosted web dashboard manages application data and settings. Browser code never receives Cloudflare account credentials.
5. Customer-local identity is the default. Otya ID federation is optional. Existing OID dependencies require explicit compatibility and migration work.
6. No customer GitHub account or Firebase project is required for the default installation.
7. Customer payment, banking, mobile-money and transactional SMS integrations use customer-owned provider accounts and customer-supplied credentials.
8. Otya-managed email, notifications, software distribution and identity federation are separate optional services with documented availability dependencies.
9. MCP is an optional operator interface, not the provisioning source of truth. Provisioning is deterministic, typed, idempotent, reviewable and auditable.
10. Customer data remains in customer-owned infrastructure and must be exportable. Core customer operations must not depend on continuous connectivity to Otya central services.

## Consequences

### Positive
- Customers control their infrastructure, data, domains and cloud billing.
- Otya can serve customers who do not use GitHub or Firebase.
- The desktop/CLI and hosted dashboard cover technical and everyday management workflows.
- Optional Otya ID provides convenience without creating identity lock-in.
- Provider abstraction reduces future infrastructure coupling.

### Costs and trade-offs
- Otya must maintain a reliable local installer, desktop app, CLI, provider adapters, migrations and recovery tools.
- Cloudflare plan features, limits and permissions vary and must be validated at runtime.
- Local identity, OID migration and optional federation require security review and thorough tests.
- Otya-managed messaging remains a service dependency for the specific features that use it.
- Customer support must distinguish Otya software issues from customer cloud and third-party provider incidents.

## Non-goals
- Otya will not silently host every customer's Opoint/OWeb runtime centrally.
- Otya will not require GitHub, Firebase or Otya ID for the default deployment.
- Otya will not store customers' mobile-money PINs, bank passwords or payment-provider master secrets in its central systems.
- MCP will not be allowed to bypass deployment plans, explicit approvals or audit controls.
