# Otya Engine Module Protocol

Experimental versioned IPC contract for a future out-of-process module host.

The crate currently provides:
- bounded 4-byte length-prefixed JSON framing;
- strict message validation and payload/frame size limits;
- per-launch HMAC-SHA-256 authentication bound to protocol version, reverse-DNS module ID, canonical manifest digest and fresh nonce;
- constant-time proof comparison;
- an explicit allowlist of operation kinds from the approved manifest;
- one in-flight invocation and request-ID matching for heartbeat/result/failure messages.

It intentionally does not:
- start or supervise child processes;
- pass secrets through inherited file descriptors;
- verify signed packages or trusted publishers;
- apply namespaces, seccomp, cgroups, rlimits or another OS sandbox;
- enforce process deadlines or kill/reap unresponsive children.

This crate is not permission to load or run untrusted code. The Linux CLI still runs only the statically linked first-party health module. Read [Module Process Boundary](../../../docs/MODULE_PROCESS_BOUNDARY.md) before using or extending the protocol.
