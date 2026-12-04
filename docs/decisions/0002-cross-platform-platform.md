# Decision 0002: Cross-Platform Application and Computing Platform

- Status: accepted
- Supersedes: Decision 0001 wherever it describes Otya as an operating system, kernel project or bootable OS distribution.
- Scope: product identity, platform boundaries and delivery direction.

## Context

The intended product is not a new Windows, Linux, macOS, Android or iOS. Otya is a new, independently installable application and computing platform that works across existing operating systems, devices and customer-controlled infrastructure.

The platform must let individuals and organizations build, install, connect and operate applications without surrendering control of their infrastructure or depending on Otya-owned servers.

## Decision

1. Define Otya as one cross-platform application and computing platform, not an operating system.
2. Otya Engine is the portable foundation installed on supported existing hosts. It does not replace the host kernel, boot process, drivers, scheduler or native user interface.
3. Treat Linux as the first exercised engineering/host target, not as the product identity or a requirement to ship a Linux distribution.
4. Design portability through tested host adapters, portable runtime interfaces, SDKs and clients for computers, phones, browsers, servers and supported cloud environments.
5. Make phone-first access a product requirement. Users must be able to manage projects and perform supported development workflows from a phone without owning a PC; workloads may run locally or on operator-controlled infrastructure.
6. Preserve the one-installation/one-operator model. Each operator controls their own users, projects, data, credentials, integrations and deployments. No mandatory Otya-hosted control plane or shared global customer database.
7. Use .ot as the native language for Otya application, module, service and automation development. Keep configuration and package metadata in appropriate structured formats; do not force every file to use .ot.
8. Integrate existing Otya projects through versioned contracts while retaining product-specific data and authorization boundaries. Omy Play remains a separate media product.
9. Use Rust for the bootstrap Engine and toolchain. Validate portable execution and interoperation with existing languages and providers rather than requiring all applications to use one language.

## Consequences

- No kernel, bootloader, desktop/mobile OS or bootable Otya OS image is required for the product.
- Engineering effort goes to the portable Engine, .ot language and compiler, runtime, host adapters, SDKs, package system, platform services and unified management experience.
- Linux can remain the first implementation target while Windows, macOS, Android, iOS and browser support are developed and verified through separate compatibility gates.
- A phone can be the user's primary interface even when the Engine workload runs on a server or cloud environment they control.
- Existing repositories, services and databases do not need to be merged. Integration must be explicit, tested and reversible.
- A platform target is not supported until its build, compatibility, security and device/browser acceptance tests pass.

## Review rule

Do not reintroduce an operating-system, kernel or bootable-distribution roadmap item unless the product owner explicitly changes this decision through a new reviewed decision. A host adapter or client must not be described as a new operating system.
