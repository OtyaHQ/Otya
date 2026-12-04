# Otya Platform Boundaries

**Purpose:** keep the product vision consistent across architecture, code, documentation and releases.

## What Otya is

Otya is an independently installable, cross-platform application and computing platform. It gives an operator a common Engine, runtime, language/toolchain, module system and management experience for building and operating digital applications across existing operating systems, devices and infrastructure.

## What Otya is not

Otya is not a new Windows, Linux, macOS, Android or iOS. It is not a kernel, Linux distribution, bootloader, desktop environment or mobile operating system. It does not replace the host's kernel, drivers, boot process, process scheduler or native user interface.

## The core promise

1. **Install independently:** an individual or organization controls its own Engine installation.
2. **Use existing devices:** the platform works through supported host adapters, clients and runtimes without asking users to abandon their current systems.
3. **Own the environment:** each operator controls identity, projects, data, domains, integrations, credentials, deployments and billing.
4. **Build with choice:** .ot is the native Otya language, but existing languages and tools remain usable through documented SDKs and APIs.
5. **Connect without lock-in:** provider integrations are optional, replaceable adapters. Basic Engine operation does not require an Otya-owned cloud.
6. **Isolate by default:** projects, data, credentials and permissions remain separate unless an operator explicitly grants access.
7. **Work phone-first:** a user can manage and use supported development workflows from a phone without owning a PC; workloads can run on the phone, another local device or operator-controlled remote infrastructure.

## Installation model

One installation represents one operator boundary. An operator may manage multiple projects and teams inside it. A second unrelated operator installs a separate Engine instance with separate users, secrets and data.

The Engine may run locally, on a customer-owned server or in a cloud environment selected by the operator. The Console may be accessed from a browser or mobile client. Remote access must be authenticated, encrypted and explicitly enabled.

## Portability model

Portability is delivered through tested host adapters and versioned runtime interfaces—not by replacing host operating systems. A platform target is supported only after its build pipeline, compatibility tests, security controls and device/browser acceptance evidence pass.

The initial engineering host may be Linux, but Linux is not the product definition. Windows, macOS, Android, iOS and browser support must be added and verified deliberately. Mobile clients and local runtime execution are distinct capabilities; an OS restriction must be documented rather than hidden.

## Existing Otya product boundaries

- OEnd retains its existing backend and integration responsibilities.
- OID retains identity and account-security authority until an installation-local alternative proves compatibility and completes a reversible migration.
- Opoint retains business rules, company authorization and financial data authority.
- O remains the private AI/owner application.
- OWeb provides browser interfaces through separate secured profiles.
- OBackup is responsible for recovery evidence, including actual restore tests.
- OHub remains public developer documentation.
- Omy Play remains a separate media product and is not part of the consolidated platform consolidation.

Integration does not require merging repositories, databases or deployment units. Use versioned contracts and explicit service grants.

## Language and file formats

.ot is Otya source code. Structured metadata remains in suitable formats such as otya.toml; distributable .otpkg packages are proposed and not yet stable. Do not rename every file to .ot merely for branding.

## Release truth

A design, source file, green CI run on a feature branch, preview deployment and production release are different evidence levels. Never describe a platform, host, integration or security control as complete until the relevant acceptance evidence is available.
