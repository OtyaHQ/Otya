# Local Otya Engine operator service

**Status:** experimental Linux-only local control service. It is not the Opoint runtime, not a network API, and not a cloud service.

## Purpose

The headless Engine needs an optional local operator control endpoint so a future desktop manager, setup wizard or approved local MCP adapter can talk to the same Engine installation without embedding engine internals.

The first implementation deliberately exposes only two read-only operations:
- ping — confirm that the local Engine operator service is alive.
- version — return the Engine version and local protocol version.

It does not expose a shell, arbitrary command execution, generic filesystem access, secret reads, account credentials, application data, installation, deployment or production mutations.

## Local transport and access boundary

On Linux, the command "otya service run" starts a foreground process and binds one Unix-domain socket at:

    $XDG_RUNTIME_DIR/otya-engine/control.sock

A named local instance uses its own instances/NAME runtime directory. The socket is mode 0600; its parent directory is created/validated as owner-only mode 0700 using the existing no-follow filesystem preparation code. The service refuses to start without a usable XDG_RUNTIME_DIR, refuses root execution through the secure directory preparation boundary, rejects unsafe existing socket paths, and removes only a stale owned socket.

No TCP port, HTTP listener, public URL or Otya-hosted endpoint is opened. The local OS user's access to the private runtime directory is the security boundary. Processes running as the same OS user are considered part of that operator's trust boundary.

## Protocol

The protocol is newline-delimited JSON, version 1, with a maximum request/response size of 4 KiB and five-second socket I/O timeouts. Unknown fields, invalid request identifiers, unsupported versions and methods outside the read-only allowlist fail closed.

The first supported methods are ping and version. A future MCP adapter should call this explicit allowlist; it must not turn the socket into a generic command bridge.

## Commands

    # Inspect the service for the default local instance
    otya service status

    # Start the foreground local service
    otya service run

    # Use another isolated local namespace
    otya service run --instance retail
    otya service status --instance retail --json

Stopping the foreground process uses normal OS process/session control (for example, Ctrl+C in the terminal). A graceful authenticated stop command is intentionally not exposed in protocol v1. If the process is killed abruptly, the next start checks that an existing socket is stale and owned before removing it.

## What this does not provide

- A systemd unit or automatic boot service.
- A background daemon supervisor or process manager.
- Product installation, package verification or updates.
- Opoint's local API, database, business schema or offline retail.
- Remote admin, TCP/HTTP access or remote MCP.
- Secret management or a customer-hosted browser console.

The service is a local control foundation for the Engine. It can keep running independently of the terminal only after an operator chooses a process manager such as systemd in a future separately reviewed integration.
