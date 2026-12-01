# ADR 0002: Customer-Owned Control Plane and Independent Identity

- Status: Accepted
- Date: 2026-12-01
- Owners: Otya architecture
- Related: [Customer-Owned Cloudflare Deployment Architecture](../architecture/CUSTOMER_OWNED_CLOUDFLARE_DEPLOYMENT.md), [Customer Management and Identity Architecture](../architecture/CUSTOMER_MANAGEMENT_AND_IDENTITY.md), [Initial Opoint/OWeb Compatibility Audit](../architecture/OPoint_OWeb_DEPLOYMENT_COMPATIBILITY_AUDIT.md)

## Context

Otya must provide useful business applications without becoming the customer's hosting provider. Customers should not need their own GitHub account, Firebase project or email-provider account to deploy the default Opoint/OWeb product profile. They should own their infrastructure and third-party business-provider relationships, while Otya supplies the engine, applications, provisioning logic, signed releases and optional managed services.

The management experience must be accessible to both technical and non-technical users. Existing Otya ecosystem deployments already depend on OEnd/OID, and Opoint's legacy dashboard still has Supabase/Prisma paths. These must not be broken by the new standalone profile.

## Decision

1. Otya Engine is the installable foundation. Opoint and OWeb are applications distributed by Otya and deployable into customer-owned infrastructure.
2. Cloudflare is the first supported infrastructure provider. The engine must use a provider abstraction to allow future providers without changing application business logic.
3. Two deployment profiles coexist:
   - **Otya ecosystem profile:** preserve the existing OEnd/OID integration and current Otya-owned deployment until a separately reviewed migration is approved.
   - **Customer-owned standalone profile:** provision the customer's account and use customer-local identity by default, with optional Otya ID federation.
4. Customers receive both:
   - A local desktop application and CLI using one shared engine control plane.
   - A web management dashboard deployed in the customer's Cloudflare account.
5. The local engine performs account-level infrastructure operations. The customer-hosted web dashboard manages application data and settings. Browser code never receives Cloudflare account credentials.
6. The initial standalone Opoint model is one isolated deployment per customer company, with multiple branches within that deployment. This is not a shared multi-customer SaaS database.
7. No customer GitHub account or Firebase project is required for the default installation. GitHub is Otya's source/review/CI system; Otya publishes signed customer-installable artifacts. Otya operates any shared Firebase/FCM configuration needed by the distributed Android application.
8. Otya manages platform email and native push delivery through separately authenticated services. Customer transactional/business SMS integrations use customer-owned provider accounts and customer-supplied credentials.
9. Customer payment, banking and mobile-money integrations use customer-owned accounts and credentials; customer provider secrets stay in the customer deployment.
10. MCP is an optional operator interface, not the provisioning source of truth. Provisioning is deterministic, typed, idempotent, reviewable and auditable.
11. Customer data remains in customer-owned infrastructure and must be exportable. Core customer operations must not depend on continuous connectivity to Otya central services.

## Consequences

### Positive
- Customers control their infrastructure, data, domains and cloud billing.
- Otya can serve customers who do not use GitHub, Firebase or Resend.
- The desktop/CLI and hosted dashboard cover technical and everyday management workflows.
- Optional Otya ID provides convenience without identity lock-in.
- Provider abstraction reduces future infrastructure coupling.
- The existing Otya ecosystem deployment is protected from an untested identity or gateway migration.

### Costs and trade-offs
- Otya must maintain a reliable local installer, desktop app, CLI, provider adapters, signed artifact distribution, migrations and recovery tools.
- Cloudflare plan features, limits and permissions vary and must be validated at runtime.
- Local identity, OID federation and legacy dashboard/data migration require security review and thorough tests.
- Otya-managed email/push remain dependencies for their specific messaging features.
- Customer support must distinguish Otya software issues from customer cloud and third-party provider incidents.
- OWeb's source/repository boundary must be resolved before a working customer website application can be deployed.

## Non-goals
- Otya will not silently host every customer's Opoint/OWeb runtime centrally.
- Otya will not require customer GitHub, Firebase, Resend or Otya ID accounts for the default standalone deployment.
- Otya will not change the current Otya ecosystem identity/deployment profile as a side effect of introducing standalone installs.
- Otya will not store customers' mobile-money PINs, bank passwords or payment-provider master secrets in its central systems.
- MCP will not be allowed to bypass deployment plans, explicit approvals or audit controls.
