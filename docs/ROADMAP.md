# Otya Platform Roadmap

This roadmap is milestone-based, not date-based. A milestone is complete only when its acceptance evidence exists. The platform toolchain and customer-owned application deployment are coordinated workstreams; the latter must not be represented as implemented merely because its architecture is approved.

## Workstream A — Otya platform and language

### Phase 0 — Foundation and decisions

**Goal:** agree on the boundaries before implementation expands.

Deliverables:
- Platform architecture.
- Otya Language 0.1 draft.
- Linux-first kernel decision.
- Rust bootstrap and self-hosting plan.
- Initial security model.
- Repository licensing and contribution decision.

Exit gate:
- Architecture reviewed.
- Language proposal reviewed.
- Licensing and contribution policy approved before external code is accepted.

### Phase 1 — Minimal bootstrap toolchain

**Goal:** execute a tiny, well-defined Otya program on a development host.

Deliverables:
- Rust workspace and CLI.
- .ot lexer and parser.
- Type checking for the supported language subset.
- Source diagnostics.
- First compiler target.
- Unit, parser and negative tests.

Exit gate:
- Documented example compiles and runs in a clean CI environment.
- Invalid programs fail with useful diagnostics.
- Supported target and host versions are explicit.

### Phase 2 — Runtime and standard library

**Goal:** run portable Otya modules with enforced permissions.

Deliverables:
- Runtime host using the selected Wasm engine.
- Versioned host interfaces.
- Capability grants and resource limits.
- Initial standard-library modules.
- Test and debugging support.

Exit gate:
- Denied capabilities are actually denied.
- Resource limits are verified.
- Runtime compatibility and failure behavior are tested.
- No unsupported security guarantee is claimed.

### Phase 3 — Engine services and package lifecycle

**Goal:** make Otya Engine useful on an existing supported Linux distribution.

Deliverables:
- Engine service manager and health reporting.
- Package manifest and dependency resolution.
- Package integrity and signature model.
- Install, update, rollback and removal flows.
- otya doctor and recovery diagnostics.

Exit gate:
- Fresh install, upgrade, rollback and uninstall pass in isolated test hosts.
- User data is preserved as documented.
- Interrupted installs recover safely.
- Packages cannot exceed their granted permissions.

### Phase 4 — Otya OS composition

**Goal:** assemble a bootable Otya operating environment.

Deliverables:
- Supported Linux kernel and boot configuration.
- Otya Engine and required system services.
- Base user experience and system settings.
- Installer/image builder.
- Hardware compatibility matrix.
- Update, recovery and accessibility experience.

Exit gate:
- Clean installation and upgrade on declared hardware.
- Boot, storage, networking, suspend/resume and peripheral tests.
- Recovery from a failed update.
- Published release notes and support policy.

### Phase 5 — Self-hosting and ecosystem

**Goal:** reduce bootstrap dependence and open a safe contribution model.

Deliverables:
- Otya compiler implementation in .ot.
- Repeatable self-hosting pipeline.
- Stable public SDK and extension interfaces.
- Contributor governance and review rotation.
- Public package and documentation infrastructure.

Exit gate:
- Reproducible bootstrap evidence.
- Security response and release process operational.
- Compatibility policy published.
- External contributions pass the same review and CI requirements as maintainer code.

## Workstream B — Customer-owned Opoint and OWeb deployment

This workstream can begin with a Rust-based Otya Engine CLI/provider layer and must not wait for the full .ot compiler. Cloudflare is the first deployment target, behind a provider interface. The accepted architecture is documented in [ADR 0002](decisions/0002-customer-owned-control-plane.md).

### B0 — Product and dependency inventory

**Goal:** identify exactly what must move, remain optional or stay customer-owned.

Deliverables:
- Opoint and OWeb repository and deployment inventory.
- OEnd/OID/Firebase/Resend and other service dependency matrix.
- Business-data ownership and migration map.
- Provider credential inventory without collecting secret values.
- Feature-to-Cloudflare-resource map, including plan/limit requirements.
- Compatibility and rollback plan for existing installations.

Exit gate:
- Every current dependency has an owner, deployment location, data classification, failure mode and migration decision.
- No existing identity, payment or customer data is removed or moved without a tested migration.

### B1 — Engine control-plane foundation

**Goal:** deliver one reliable local engine interface shared by desktop and CLI.

Deliverables:
- Versioned infrastructure-provider interface.
- Cloudflare provider implementation.
- OAuth/API-token credential flow with least privilege.
- OS credential-store integration.
- Account and permission inspection.
- Resource inventory and plan/diff output.
- Typed errors, audit events and structured redacted logs.

Exit gate:
- A local CLI can connect to a development Cloudflare account without GitHub or Firebase.
- Tokens are not written to source files, browser storage or ordinary logs.
- Missing permissions and unsupported account features are explained before apply.

### B2 — Declarative manifests and provisioning

**Goal:** provision only the resources an application release requires.

Deliverables:
- Versioned application/deployment manifest schema.
- Cloudflare resource graph for a minimal Opoint/OWeb deployment.
- Dry-run, plan, approval and apply operations.
- Idempotent create/update behavior and drift detection.
- Resumable operations and deployment receipts.
- Customer approval gates for destructive actions and production migrations.

Exit gate:
- Repeated apply does not create duplicate resources.
- Partial failure can resume or safely roll back.
- Destructive operations require explicit approval.
- Account limits and plan requirements are validated before provisioning.

### B3 — Artifact delivery and application deployment

**Goal:** deploy signed application builds without requiring customer GitHub access.

Deliverables:
- Signed artifact and provenance format.
- Otya release/artifact distribution contract.
- Worker and static asset deployment adapter.
- D1 schema/migration lifecycle, plus only the additional resources required by the manifest.
- Environment separation for development, staging and production.
- Deployment health checks and rollback metadata.

Exit gate:
- A clean test account receives an application build through the Otya installer/CLI.
- Artifact signatures and compatibility are verified before activation.
- Failed deployment does not silently replace a working release.

### B4 — Desktop, CLI and customer-hosted web management

**Goal:** provide both everyday management and powerful operator workflows.

Deliverables:
- Desktop application using the same engine API as CLI.
- CLI non-interactive mode and approval controls.
- Opoint/OWeb web dashboard deployed into the customer's Cloudflare account.
- Authenticated app APIs and server-side authorization.
- Clear separation between local infrastructure administration and in-app business administration.

Exit gate:
- Desktop and CLI perform the same supported engine operations.
- Closing the desktop app does not stop the customer's deployed dashboard.
- Browser code never receives Cloudflare account credentials.

### B5 — Local identity and optional Otya ID

**Goal:** keep customer identity independent while offering optional federation.

Deliverables:
- Customer-local identity for the customer-owned deployment profile.
- Organization/branch membership, roles and sessions.
- Secure recovery, MFA/passkeys where supported, rate limits and audit events.
- Optional Otya ID OIDC federation adapter.
- OID compatibility and data migration tooling.

Exit gate:
- A local administrator can create, sign in and recover access without Otya ID.
- Federated login grants no business role without explicit local membership.
- Federation can be disabled without locking out the local recovery administrator.
- Existing OID-dependent installations pass migration and rollback tests.

### B6 — Messaging and third-party providers

**Goal:** separate Otya platform communications from customer business integrations.

Deliverables:
- Optional Otya-managed platform email/notification capability with documented dependencies.
- Customer-configured business email option and sender verification.
- Customer-owned transactional SMS adapters, including supported EgoSMS integration where contract and API details are verified.
- Payment/mobile-money/banking provider adapter contracts.
- Web Push and mobile push feasibility and credential requirements documented.

Exit gate:
- Customer transaction messages use customer-approved provider credentials.
- Provider secrets are write-only in UI and redacted from logs.
- No notification is treated as payment proof.
- Provider sandbox and webhook signature/replay tests pass before live enablement.

### B7 — Operations, recovery and production readiness

**Goal:** make customer deployments maintainable without Otya hosting the application.

Deliverables:
- Health checks, drift reporting and repair plans.
- Backups, restore and export/import tooling.
- Signed updates, compatibility checks and staged rollout controls.
- Audit and support bundles with secret redaction.
- Revocation, disconnect and safe uninstall.
- Disaster recovery and customer runbooks.

Exit gate:
- Backup restore is demonstrated in a clean test account.
- Upgrade, rollback, disconnect and uninstall tests pass.
- Core customer operations continue when optional Otya central services are unavailable.
- Costs, quotas, availability constraints and support boundaries are documented.

## Always-on quality requirements

Every phase and workstream must preserve:

- Backward compatibility or a documented migration path.
- Automated tests and clean-build evidence.
- Security review for permissions and native code.
- Dependency and artifact provenance.
- Performance measurement on declared reference hardware.
- Installation and recovery documentation.
- Clear distinction between designed, implemented, tested and deployed features.
- Data export and a tested recovery path.
- Least-privilege access and redacted logs.

## Explicit non-goals for the first release

- Writing a replacement kernel before the engine has proven its value.
- Requiring customers to create GitHub or Firebase accounts for default Opoint/OWeb installation.
- Making Otya ID mandatory for customer-local identity.
- Hosting all customer Opoint/OWeb application data centrally.
- Giving ordinary apps unrestricted root or Cloudflare account access.
- Claiming every third-party API or service will work automatically.
- Publishing a production or security certification without evidence.
