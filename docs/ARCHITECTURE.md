# Otya Platform Architecture

**Status:** proposed architecture for an experimental, cross-platform application and computing platform.

## 1. Product definition

Otya is an independently installable platform that provides a consistent way to build, package, run, connect and operate applications across existing operating systems, devices and customer-controlled infrastructure.

Otya is not a replacement operating system, kernel, Linux distribution, desktop environment or mobile operating system. It does not own the host boot process, kernel, hardware drivers or native device UI. It runs above supported host operating systems and uses their documented interfaces.

The product is one platform with cooperating layers:

1. Otya Engine — portable core and host integration.
2. Otya Language and Toolchain — .ot compiler, developer tools and package creation.
3. Otya Runtime — execution of portable packages under capability and resource controls.
4. Platform Services — optional installation-local identity, storage, secrets, jobs, integrations, observability and recovery.
5. Modules and Applications — independently versioned projects that use platform contracts.
6. Console, SDKs and Clients — browser, desktop, mobile and CLI access.

## 2. Operator and installation model

One installation belongs to one individual or organization and is controlled by that operator. It can manage multiple projects, apps, environments, domains, repositories, teams and workloads.

Each project has its own:
- Data authority and storage namespace.
- Application authorization and permissions.
- Credentials and provider connections.
- Configuration and deployment lifecycle.
- Logs, backup policy and recovery procedure.

Sharing a platform service is opt-in and requires an explicit, auditable, project-scoped grant. Separate operators install separate Engine instances. Otya must not depend on a vendor-operated global control plane or mandatory shared customer database.

An installation may run on a personal computer, customer-owned server, private infrastructure or a cloud account controlled by the operator. Local management must remain possible without an Otya-hosted service.

## 3. Portability and host adapters

The platform must use stable host and runtime interfaces rather than exposing operating-system-specific behavior to every application.

The Engine is responsible for mapping approved platform interfaces to supported host capabilities: filesystem, networking, process lifecycle, clock, secure storage, notifications and selected device access. Each adapter declares supported versions, permissions, limitations and failure modes.

Target environments include:
- Linux, Windows and macOS hosts.
- Android and iOS clients, with local execution only where the OS allows the required capabilities.
- Web browsers and progressive web applications.
- Customer-owned servers and supported cloud environments.
- Remote/phone-first development and administration.

These targets are a compatibility direction, not a support claim. Linux is the first exercised development target because the current Rust implementation and CI use it. Every additional host or device requires platform-specific build pipelines, compatibility tests, security review and real-device or browser verification.

Phone-first use is a product requirement: a user must be able to access the Console, manage projects and use supported developer workflows from a phone without owning a PC. The actual workload can run on the phone, another local device or the operator's remote infrastructure, depending on the target and user choice.

## 4. Otya Engine

The Engine is the portable platform foundation. Its responsibilities include:
- Loading and supervising platform services and application workloads.
- Hosting supported Otya runtimes and modules.
- Enforcing package capability grants and resource budgets.
- Providing versioned local APIs and service discovery.
- Managing package installation, verification, update and rollback.
- Managing configuration and installation lifecycle.
- Providing diagnostics, health reporting and recovery hooks.
- Coordinating local or remote deployments through explicit provider adapters.

The Engine must not assume root/administrator access for ordinary applications. Privileged operations require explicit operator approval and narrowly scoped host integration.

## 5. Otya Language and toolchain

Otya source uses the .ot extension. The language is intended for application logic, services, modules and automation.

The toolchain will provide:
- Lexer, parser and source diagnostics.
- Type checking and module/import validation.
- Formatter, compiler and build metadata.
- Test runner and debugging support.
- Package creation and dependency management.
- A documented bootstrap path toward eventual self-hosting.

Rust is the bootstrap implementation language. Otya applications should not need to be written in Rust. Existing languages should remain usable through stable SDKs, APIs and interop contracts.

The package manifest remains structured configuration (initially otya.toml). A distributable .otpkg archive is proposed, but its binary layout, dependency protocol, signing and trust policy are not stable yet. Not every file needs a .ot extension.

## 6. Runtime and execution model

The initial portable module target is WebAssembly, aligned with WASI and the WebAssembly Component Model where practical. Wasmtime is an initial runtime candidate and must be validated against performance, compatibility, host support and security requirements.

Applications receive no ambient access to the whole host. A package declares requested capabilities; the operator or user reviews and grants them. The runtime or host adapter enforces the granted access.

Capability examples include bounded application data access, declared network scopes, notifications, selected device interfaces and explicitly approved system operations. A manifest request is not an authorization grant.

Resource controls should cover execution time, memory, CPU, concurrency and I/O where the selected runtime and host permit them. A sandbox reduces risk; it does not eliminate vulnerabilities in native extensions, host interfaces, dependencies or the host OS.

## 7. Shared platform services and provider integrations

Platform services are reusable capabilities, not mandatory global services. Candidate services include:
- Installation-local users, groups, identity federation and access policy.
- Project-scoped secret references and encrypted credential storage.
- Storage adapters and module-owned schema migrations.
- Jobs, schedules, queues and durable operations.
- API, webhook, email, notification and provider adapters.
- Audit logs, metrics, traces, health checks and incident records.
- Backup, restore, export and migration tools.

Each service must have a versioned contract, clear owner, permission model, data boundary, health check, failure behavior and conformance tests.

Third-party providers remain external dependencies. Otya cannot guarantee a provider API is legal, available, correct or compatible merely because a connector exists. Provider calls must report unknown outcomes honestly and use idempotency/reconciliation where supported.

## 8. Applications and ecosystem integration

Otya applications are independently versioned projects or modules that consume Engine contracts. They do not need to share one codebase or database.

Existing Otya products keep their current ownership and authorization rules:
- OEnd remains the existing backend, gateway and service integration layer.
- OID remains the existing identity and account-security service until an installation-local identity replacement passes compatibility and security review.
- Opoint remains the authority for its business and financial records.
- O remains the private AI/owner application.
- OWeb provides browser experiences through explicit application profiles.
- OBackup provides recovery services and must prove restore, not only backup capture.
- OHub remains public developer documentation.
- Omy Play remains a separate media product outside the consolidated platform.

Integration must use reviewed, versioned interfaces and reversible migrations. The Engine must not silently become a second identity authority, financial ledger or shared database.

## 9. Interfaces and developer experience

The planned otya CLI should support project creation, validation, build, run, test, formatting, packaging, installation, diagnostics and deployment planning. Actual commands must be documented only after they exist and pass tests.

The Console and SDKs should provide consistent workflows across browser, desktop and mobile clients. A phone user must be able to manage an installation and use supported development features remotely. The platform must not require a desktop PC for every workflow.

## 10. Security and trust boundaries

The threat model includes malicious packages, dependency substitution, compromised update sources, resource exhaustion, unsafe native extensions, credential leakage, cross-project access and compromised host integrations.

Minimum design requirements:
- Deny-by-default capabilities.
- Project and installation isolation.
- Least-privilege service grants.
- No root privileges for ordinary workloads.
- Verified package/update metadata and a reviewed signing model.
- Encrypted secret storage and redaction of sensitive logs.
- Explicit approval for privileged or billable production operations.
- Bounded resource use, safe retries and auditability.
- Security review and incident response for native components and host adapters.

Do not claim security certification or production readiness until controls are implemented and independently tested.

## 11. Explicit non-goals

Otya is not intended to:
- Replace Windows, Linux, macOS, Android or iOS.
- Create a new kernel, bootloader, hardware-driver stack or desktop/mobile OS.
- Require users to abandon their existing devices or operating systems.
- Require Otya-owned cloud accounts or a central Otya customer database.
- Force all applications into one repository, process, database or programming language.
- Replace existing Otya product databases or identity services before migration evidence exists.
- Guarantee third-party providers or APIs will always work.

## 12. Quality and release gates

Source code or a passing CI run is not enough to call a feature complete. Each release must publish evidence appropriate to its claims:
- Unit, integration, conformance and negative tests.
- Supported host/device and browser matrix.
- Installation, upgrade, rollback, uninstall and recovery tests.
- Security, dependency and artifact provenance checks.
- Isolation and authorization tests across projects.
- Compatibility tests between Engine, compiler, runtime, SDK and package versions.
- Performance and resource measurements.
- Real-device verification for mobile features.
- Clear status distinguishing designed, implemented, CI-tested, manually verified and production-deployed.
