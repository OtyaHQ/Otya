# Project-Scoped Application Context

**Status:** implemented in the Engine SDK on the review branch; host-adapter integration remains required.

## What the SDK enforces

The application SDK contract is version 2. A route declared as `AccessPolicy::ProjectScoped` is dispatched only when:

- the caller is authenticated;
- the trusted host attached installation and project context;
- the context audience exactly matches the receiving application's manifest ID;
- every route-declared capability is present.

Missing project context, wrong audience or missing capabilities are denied. Existing `Public` and `Authenticated` routes retain their previous behavior.

## Trusted host flow

The host adapter must perform these steps before constructing a request:

1. Authenticate the human or workload identity using the configured identity authority.
2. Resolve the target installation and project from trusted server-side state.
3. Verify that the authenticated principal is a member of that project and is allowed to call the target application.
4. Resolve the receiving application's exact manifest ID as the audience.
5. Compute the narrow capability grants for this request; never copy arbitrary scopes from a client.
6. Generate a request/correlation ID.
7. Construct `CallerContext::from_verified_project_host` and dispatch the request.

Example:

```rust
use otya_engine_sdk::{CallerContext, HttpMethod, ApplicationRequest};

let caller = CallerContext::from_verified_project_host(
    verified_subject,
    verified_installation_id,
    verified_project_id,
    verified_calling_component_id,
    "org.example.catalog",
    generated_correlation_id,
    granted_capabilities,
)?;

let request = ApplicationRequest::new(
    HttpMethod::Get,
    "/api/v1/catalog/project/summary",
    Vec::new(),
    caller,
);
let response = registry.dispatch(request);
```

The values above must come from verified host-side authorization decisions. Do not populate them from client-supplied `X-User-ID`, installation/project headers, query parameters or JSON fields.

## Application data isolation

The SDK can provide and validate context; it cannot automatically scope an application's database queries. A project-scoped handler must:

- use `request.caller().project_context()` as the source of installation and project identifiers;
- include the verified project identifier in every project-owned database query and write;
- use the installation identifier to select the correct installation boundary;
- never accept a project identifier in the request body as an override;
- apply database constraints or row-level security where available;
- check a separate capability for every sensitive operation.

A project-scoped route is not permission to read every project in an installation. Cross-project work requires an explicit service grant and separately authorized API call.

## Important boundary

`from_verified_project_host` is a trusted-host constructor, not a login or token verifier. It does not validate OID/JWT signatures, membership records, sessions, API keys or provider credentials. The host adapter remains responsible for those checks.

The caller context is in-process metadata. It must not be accepted as a serialized request from an untrusted network client. A remote adapter must authenticate and authorize the request first, then construct a fresh context.

This change establishes the SDK and dispatcher boundary. It does not yet connect OID, OEnd, Opoint or the other deployed services, and it does not automatically enforce data filtering inside application-owned databases. Those integrations require adapter implementations and end-to-end isolation tests.
