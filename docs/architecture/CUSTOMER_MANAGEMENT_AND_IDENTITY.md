# Customer Management and Identity Architecture

Status: Approved architecture specification; implementation not yet complete.
Parent: [Customer-Owned Cloudflare Deployment Architecture](CUSTOMER_OWNED_CLOUDFLARE_DEPLOYMENT.md)
Decision: [ADR 0002 — Customer-Owned Control Plane](../decisions/0002-customer-owned-control-plane.md)
Compatibility: [Opoint and OWeb Deployment Compatibility Audit](OPoint_OWeb_DEPLOYMENT_COMPATIBILITY_AUDIT.md)

## 1. Management surfaces

Otya provides two management surfaces that use the same engine contracts.

### Local desktop application
- A guided installer and first-run setup experience.
- Cloudflare account connection and account selection.
- Resource discovery, permission checks and plan preview.
- Approve/apply, deployment progress, logs and health status.
- Secret-entry workflows that write directly to the target secret store without echoing secret values.
- Backup, export, upgrade, rollback and disconnect controls.
- A safe repair workflow that previews changes before applying them.

### CLI
The CLI is the automation-friendly interface to the same engine APIs. It must support non-interactive use for scripts and CI, while refusing destructive operations unless an explicit approval mechanism is supplied.

Initial command contract (names are proposals to validate during implementation):

```text
otya doctor
otya account connect cloudflare
otya account inspect
otya app install opoint
otya app install oweb
otya plan
otya apply
otya status
otya logs
otya secrets set <name>
otya backup create
otya export
otya upgrade
otya rollback
otya disconnect
```

The desktop UI must not implement its own provisioning logic. It calls the same typed engine operations as the CLI.

### Customer-hosted web dashboard
- Deployed into the customer's Cloudflare account with the selected application.
- Manages business data, staff, roles, branches, sites, configuration and app-level integrations.
- Calls authenticated server-side application APIs.
- Never receives or stores the customer's Cloudflare account token.
- Does not expose infrastructure administration actions that require account-wide Cloudflare authority.
- Continues to operate when the local desktop app is closed or the customer's GitHub account is unavailable.

## 2. Three-plane and deployment-profile architecture

1. **Local control plane:** Otya Engine, desktop app and CLI. Holds the customer's delegated infrastructure credential in the local OS credential store. Executes plan/apply, deployment, migrations and infrastructure reconciliation.
2. **Customer application plane:** Opoint and OWeb Workers, databases, storage, queues and customer-hosted dashboards. Owns and processes customer data.
3. **Optional Otya service plane:** signed release metadata, artifact distribution, documentation, optional Otya ID federation, managed email and native push delivery. It is not the customer application runtime and must not be required for core customer transactions.

Two profiles coexist:
- The existing Otya ecosystem profile preserves its central identity/gateway integration until a separately reviewed change is approved.
- The customer-owned standalone profile runs in the customer's Cloudflare account and has customer-local identity by default. It must not depend on private service bindings into another Cloudflare account.

The three planes use versioned, authenticated interfaces. Avoid a hidden always-on Otya dependency.

## 3. Identity model

### Standalone default: customer-local identity
Each standalone deployment owns its users, organization memberships, sessions, roles, recovery policy and audit events. For a suite deployment, Opoint and OWeb may use one customer-local identity service. Separate customer deployments remain separate identity/security boundaries unless the customer explicitly configures federation.

Identity requirements:
- Secure password hashing using a maintained, parameterized password-hashing implementation.
- Session rotation, expiration, revocation and CSRF protection where applicable.
- MFA support, prioritizing passkeys/WebAuthn and supporting an appropriate recovery method.
- Email verification and recovery flows that do not reveal whether an account exists.
- Rate limits and abuse monitoring for authentication endpoints.
- Server-side authorization on every protected action.
- Organization, branch and role membership enforced by the backend, never by trusting UI state.
- Auditable administrative changes, role changes, recovery and session revocation.
- Export and documented account migration procedures.

### Optional: Otya ID federation
Otya ID may act as an optional identity provider/federation service through standard OIDC flows. Federation must use explicit tenant configuration, issuer and audience validation, redirect URI allowlists, state/nonce validation, PKCE where applicable, and clear account-linking rules.

Otya ID must not silently become the source of truth for customer business permissions. Customer-local membership and role assignments remain authoritative. A federated login proves identity; it does not grant business privileges by itself.

### Existing Otya ecosystem identity compatibility
The current Otya ecosystem profile continues to use its existing shared identity authority. Do not change that profile as a side effect of creating standalone customer installs.

Before any future OID migration, inventory the current account model, credential/session format, token claims, recovery flow and dependent applications. Implement a compatibility adapter or explicit migration plan. Never delete or invalidate existing identity records without a tested migration, customer communication and rollback path.

## 4. Credential and secret boundaries

- Cloudflare account credentials are held by the local engine in the OS credential store or protected equivalent.
- Application secrets are provisioned into the target customer's secret store using the engine's authorized operations.
- Browser code never receives Cloudflare account credentials, payment API secrets, SMS API keys or other provider master credentials.
- Secret values are write-only in management UI after initial entry; logs and telemetry must redact them.
- A customer can rotate or revoke credentials without contacting Otya support.
- Do not collect or store bank PINs, mobile-money PINs, card security codes or end-user OTPs as provider credentials.

## 5. Offline and central-service independence

If Otya's optional service plane is unavailable:
- Existing Opoint and OWeb deployments continue serving customer traffic.
- Customer-local authentication continues.
- Business records, ledger operations and locally configured payment/banking integrations continue subject to their own providers' availability.
- Customer-configured transactional SMS continues subject to its selected provider's availability.
- The local engine can manage deployments using cached, verifiably signed release metadata and artifacts where available.
- New releases, Otya ID federation, Otya-managed email, native push and central entitlement checks may be unavailable, and must be shown as such.
- No central outage may silently corrupt or lock customer data.

License design must not make core data access or transaction processing contingent on contacting Otya for every request. Any paid-feature enforcement must be documented, bounded and include a safe recovery/grace policy.

## 6. Acceptance tests

- Install and manage Opoint/OWeb through both desktop and CLI against a test Cloudflare account.
- Verify the web dashboard has no Cloudflare account token in HTML, JavaScript, browser storage, network responses or logs.
- Close the desktop application and confirm the customer-hosted web dashboard continues to function.
- Disconnect Otya's optional service plane and confirm core customer operations continue.
- Create and recover a customer-local administrator without Otya ID.
- Enable Otya ID federation, verify login, then disable federation and confirm the local recovery administrator still works.
- Verify a federated user receives no business permissions without explicit local membership and role assignment.
- Verify the existing Otya ecosystem identity profile remains unchanged.
- Verify secret rotation, redaction, revocation and export behavior.
