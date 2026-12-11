# Otya Product and Repository Map

**Reviewed:** 11 December 2026  
**Evidence level:** repository README and architecture-document review only. This is not a full source-code, deployment, database or production audit.

This file is the working register for making the Otya products one coherent platform. The central Engine repository is the platform architecture and shared-contract source of truth. Product source repositories remain independently reviewable and deployable until an approved consolidation proves safe.

## Product and repository ownership

| Domain | Repository observed | Verified responsibility in the current repository README | Integration rule |
|---|---|---|---|
| Otya Platform / Engine | [OtyaHQ/Otya](https://github.com/OtyaHQ/Otya) | Independently installable Engine, native .ot toolchain, runtime and shared platform contracts | Own generic capabilities, installation model, SDKs, toolchain and versioned interfaces |
| Shared backend / API gateway | [OtyaHQ/OEnd](https://github.com/OtyaHQ/OEnd) | API gateway, backend service integrations, webhooks, notifications and shared server-side services; its README says it hosts OID | Keep as a bounded backend integration service; connect using authenticated versioned contracts rather than Engine access to private product databases |
| Person identity (OID) | Hosted by / described within OEnd; no separate OID repository was identified in the current organization repository search | Shared person authentication, sessions and identity | One person identity may be reused where products opt in; it must not grant company, owner or financial permissions by itself |
| Business and finance | [OtyaHQ/OPoint](https://github.com/OtyaHQ/OPoint) | Company membership, branches, retail, inventory, financial records, reconciliation and audit | OPoint remains the authority for its ledger, business rules and financial authorization |
| Owner intelligence | [OtyaHQ/O](https://github.com/OtyaHQ/O) | Private owner-facing intelligence app; privileged execution stays server-side and approval-gated | Owner data and permissions remain private; never flow to consumer or ordinary business clients |
| Media application | [OtyaHQ/Omy](https://github.com/OtyaHQ/Omy) | Omy Play local-first media playback, local library, Send, Private and optional connected features | Keep playback, local files and Private data local and independent of cloud/Engine availability; only opt-in account and metadata integrations use shared contracts |
| Public documentation | [OtyaHQ/OHub](https://github.com/OtyaHQ/OHub) | Public developer and partner documentation, safe examples and product guidance | Public documentation only; never use as the private operations console or product backend |
| Browser application | [OtyaHQ/OWeb](https://github.com/OtyaHQ/OWeb) | Its current README describes a browser workspace for OPoint, using OPoint APIs and preserving OPoint authorization | Keep browser-only and data-free of its own; scope conflict below must be resolved before broader consolidation |
| Organisation profile / community assets | [OtyaHQ/.github](https://github.com/OtyaHQ/.github) | Special GitHub organisation repository was found; its profile README was not verified in this review | Keep organisation profile/community assets separate from Engine runtime and private product source |
| Backup and recovery domain | No standalone OBackup repository was identified in the current organization repository search; OBackup is referenced in OEnd architecture material | Intended backup and recovery responsibilities are mentioned, but current code/owner not yet verified | Do not claim it is an implemented standalone module until repository, service owner, key custody and restore evidence are audited |

## Important unresolved product naming decision: OWeb

The current OWeb repository README calls OWeb the **browser workspace for OPoint**. The current OEnd and OHub README material also describes OWeb as the **public Otya website / web application frontend**, while OHub is described as public developer documentation.

These roles are not interchangeable. The owner must approve one of these outcomes before changing repos, domains, routes or deployments:

1. OWeb is the OPoint browser workspace, and the corporate Otya website has a separate name/repository; or
2. OWeb is the corporate website and OPoint's browser workspace gets a separate name/repository; or
3. OWeb is a product family with clearly isolated site and OPoint workspace applications, distinct deployment units and ownership.

Until that decision is made, the Engine must not import an OWeb frontend as a generic shared UI or change its production API/domain routes. OHub remains the public developer documentation surface in all cases.

## The unified platform boundary

One Otya project means one product identity and shared technical foundations:

- one installation, upgrade and compatibility model for each operator;
- one Engine core and capability/permission model;
- one .ot language/toolchain and coordinated developer CLI;
- one set of versioned identity, application, event, job, audit, storage, secret, notification and provider contracts;
- one module/adapter catalogue and compatibility policy;
- one operator console, diagnostics, release, backup and recovery experience;
- separate product application data, authorization, frontend, release cadence and rollback.

It does **not** mean one database, one giant runtime process, one provider account, or one deployment for every product. A module may be enabled independently and receives only explicit capabilities.

## Authority and data boundaries

| Information or operation | Authority that must remain in control |
|---|---|
| Installation configuration, Engine keys, project inventory and Engine grants | The operator's own Otya installation |
| Person sign-in, sessions and shared identity | OID / OEnd identity service, with the current deployed contract preserved |
| Company membership, branch access, inventory, ledger and financial approval | OPoint |
| Owner-only intelligence, memory and privileged approvals | O, through server-side owner authorization |
| Device media library, playback and Private media | Omy Play on the user's device; Omy's own connected API owns only its product-connected data |
| Public documentation and safe developer examples | OHub |
| Browser session and presentation | The browser product's approved BFF/API boundary; it cannot create a new source of truth |
| Provider credentials, signing keys and backups | The owning operator/product, with scoped custody and verified restore procedures |

Shared Engine services may process durable jobs, deliver events, record generic audit envelopes, provide storage abstractions and transport notifications. They must not silently become the business ledger, owner memory store or media library.

## Recommended consolidation path

1. **Unify the architecture first:** use this map and the unified architecture as the contract for names, responsibilities, security and data authority.
2. **Publish shared contracts once:** schemas, SDKs, API compatibility, OID operation context, service identity, capability grants, error semantics and event/job envelope.
3. **Make Engine integration additive:** one disposable staging installation can connect one sample project and one OEnd canary without moving product data or changing production routes.
4. **Extract generic reusable modules only:** jobs, audit, notification transport, webhook inbox/outbox, secrets interfaces and health/diagnostics may become platform modules after ownership and compatibility tests exist.
5. **Integrate products one at a time:** OPoint, Omy Play, O and OWeb retain their domain data and rollback path. OHub documents the public contracts. OBackup is added only after its current owner and implementation are identified.
6. **Consider one source workspace only after proof:** a product can move into a shared workspace only when its licence, dependencies, CI, secrets, release ownership, data isolation, rollback and maintainer permissions are documented and tested.

## Exit criteria for “one Otya project”

A clean installation must be able to:
- install the Otya Engine once and register multiple product projects;
- view each project's owner, repository, runtime, environment, API contract and release state;
- share selected platform services only through explicit project grants;
- build a native .ot project or integrate an existing language;
- operate connected products without cross-product database access;
- upgrade or roll back one product without taking down another;
- preserve separate installation ownership, provider credentials, user data and recovery authority.

Until these criteria are demonstrated, describe the platform as an integrated architecture under active development, not as a finished unified ecosystem.
