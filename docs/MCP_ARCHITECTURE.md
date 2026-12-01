# Otya MCP architecture and security boundaries

**Status:** architecture decision. No Otya Engine or Opoint MCP server is shipped yet.

## Decision

MCP is an optional AI integration interface around Otya's existing versioned APIs and operator controls. It is not the Engine itself, a replacement for REST APIs or webhooks, a database protocol, or a requirement for Android and OWeb users.

Do not build one unrestricted MCP server that combines business actions, Engine administration and all provider credentials. Use separate servers with separate identities, scopes, deployments and audit trails.

## 1. Otya Engine Operator MCP

**Audience:** a developer or operator who has installed Otya Engine on their own computer or server.

**Deployment:** start with a local process using a local MCP transport. The operator's local OS account and selected Engine installation define the boundary. Remote access is a separate future deployment and must use the current MCP HTTP authorization model.

**Initial read-only tools:**
- engine.version — Engine and API versions.
- engine.doctor — non-mutating local diagnostics.
- engine.paths.inspect — inspect installation paths without creating them.
- engine.projects.list — list projects visible to the local operator.
- engine.distribution.validate — validate a local distribution manifest.
- engine.deployment.preview — produce a non-mutating plan from explicit inventory.
- engine.releases.discover — return public release metadata and official download links.

The first release must not expose a generic shell, arbitrary code execution, unrestricted filesystem access, raw environment dumps, secret reads, account-token export or production apply. A model must not be able to turn an ordinary diagnostic tool into an administration backdoor.

Later write tools may include installation, update, backup or deployment actions. Each needs a distinct capability, an explicit target installation, a reviewable plan, operator confirmation, idempotency, audit and recovery. A preview is not approval.

## 2. Opoint Business MCP

**Audience:** an authorized Opoint owner or staff member connecting an AI client to their own business workspace.

**Deployment:** an optional MCP adapter associated with that customer's Opoint installation. It may run beside the customer's API or be exposed through the customer's approved API host. It is not a global Otya-hosted customer pool and must not require the Otya owner's Cloudflare account.

**Integration rule:** every MCP tool calls the same versioned Opoint API used by Android and OWeb. The MCP server never connects directly to D1, PostgreSQL, SQLite or another business database.

**First release should be read-only**, with tools such as:
- business summaries and permitted branch overviews;
- inventory search and stock-level reads;
- sales and transaction history reads;
- approved reports and reconciliation status reads;
- provider integration status reads that do not disclose credentials.

The server derives company, branch, role and resource scope from the authenticated caller. It must not accept a free-form company ID or branch ID as proof of authorization. Opoint's API rechecks each request and records it in the normal audit trail.

Later write capabilities may create drafts, such as a stock-adjustment draft or purchase-order draft. High-impact financial actions, payment requests, refunds, settlement, journal posting, provider-float changes and permission changes must not be executable merely because an AI requested them. They require Opoint's authorization, a separate human review and confirmation, server-side idempotency and a durable audit record. An AI tool must never mark an unconfirmed payment as settled.

## 3. Public Otya discovery

The public Otya website does not need a privileged MCP server merely to expose documentation and downloads. It publishes public documentation and source links, the machine-readable descriptor at /.well-known/otya-engine.json, and links to GitHub Releases metadata and the official download URL returned for each release asset.

An AI client can read this public descriptor and public GitHub release metadata without access to an Otya account, Cloudflare credentials or Opoint customer data. A read-only documentation MCP can be considered later if a concrete client need justifies it.

## Identity and authorization

MCP does not grant business permissions by itself. Otya must preserve the principal and permissions that a normal API request requires.

For remote HTTP MCP servers, implement the current official MCP authorization specification for the selected protocol release. Validate token issuer, expiry, scopes and audience. Accept only tokens explicitly issued for the MCP resource. Never forward the MCP client's access token to Opoint or another upstream API; obtain a separate, narrowly scoped upstream credential or delegated token where required.

Official references:
- https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization
- https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/security-considerations

For local MCP processes, bind the process to the installing OS user's access and local installation. Use OS-protected credential storage or explicitly supplied scoped credentials. Do not print secrets into tool output, diagnostics or model context.

## Tool design rules

1. Narrow verbs: expose named business operations, not generic SQL, HTTP, shell or run-any-command tools.
2. Least privilege: read and write scopes are separate. Every tool documents what it reads or changes.
3. Server-side authorization: Opoint rechecks company, branch and resource scope for every call.
4. No token passthrough: the MCP access token is not an upstream provider token.
5. Human approval: consequential writes require a reviewable draft and explicit confirmation outside the model's own decision.
6. Idempotency: state-changing calls use server-side idempotency keys.
7. Audit: record actor, installation, tool, target, outcome, correlation ID and approval reference without logging credentials or sensitive provider payloads.
8. Safe errors: return useful non-sensitive failure codes, not stack traces, secret values or unrestricted provider responses.
9. Data minimization: return only fields the caller can access and needs for the task.
10. Compatibility: declare supported Opoint API and Engine API versions; reject incompatible versions.

## What does not belong in MCP

- Android and OWeb client-to-API communication; those remain on Opoint's ordinary authenticated API.
- Direct database administration for Opoint customer data.
- A universal Cloudflare account token or unrestricted Cloudflare tools.
- Generic terminal access, arbitrary code execution or unrestricted local file access.
- Payment PINs, OTPs, private keys, signing seeds, API secrets or database connection strings in tool arguments or results.
- Any mechanism for bypassing company membership, branch permissions, provider verification or human approval.

## Otya Cloudflare console boundary

The Otya owner console is a separate owner-only web area in OWeb. Any future Cloudflare tools must use the Otya operator's explicitly authorized account connection, narrow scopes, server-side credential storage, resource previews, confirmation for mutations and an audit trail. They must never be available to an Opoint customer simply because the customer uses OWeb.

The current Engine Cloudflare adapter performs read-only token checks and inventory. It is not a production OAuth integration or resource-mutation engine.

## Delivery sequence

1. Finalize Opoint API authorization and audit contracts.
2. Define MCP tool schemas and negative authorization tests for company and branch isolation.
3. Build a local, read-only Engine Operator MCP against existing diagnostics and manifest validation commands.
4. Build a read-only Opoint MCP adapter against approved Opoint API endpoints.
5. Add draft-only workflows for carefully selected state changes.
6. Add confirmed writes only after idempotency, approval, recovery and security reviews pass.
7. Add owner-only Cloudflare tools only after the separate control API and credential lifecycle are production-ready.

No MCP server should be advertised as available until its transport, authorization, permissions, tests, deployment package and release artifacts exist.