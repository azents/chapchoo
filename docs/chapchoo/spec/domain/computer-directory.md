---
title: "Control directory authority"
---

# Control directory authority

The durable directory chooses current component owners and excludes expired, revoked or draining authority. Listener and native effect lifetime are separate owners.

# Computer Control Directory Authority

These are application/storage operations, not evidence of an active component
listener, peer server, Kubernetes adapter or deployed Control. Runtime activation
and generated transport have separate contracts. Table relationships, credential
recovery, explicit preparation and cleanup ownership are described in
[Computer storage](computer-storage.md).

## Registration and Current Ownership

Repository registration issues an opaque process ID for each Control
registration. Reusing an endpoint does not reuse process identity. The persisted
registration includes the reachable endpoint, draining flag and renewal/expiry.
The service rejects wildcard advertised addresses, credentials, query/fragment,
non-root paths and unsupported schemes. The caller must make the listener ready
before registration; registration does not start or verify a listener.

Control registration is insert-only. Renewal refuses an expired or draining
registration rather than reviving an old process. Directory defaults are 60-second
Control and component validity; actual renewal scheduling belongs to runtime.
Draining is monotonic. After the drain transaction commits, separate withdrawal
removes only that exact process's Provider/Connector route rows. It does not
require component credentials to remain valid during owned shutdown, and cannot
remove a successor owned by a different Control. Registration and route expiry
already deny authority independently of physical row removal.

On a locked Standalone installation, [the local store](../../../../rust/crates/persistence/src/standalone.rs)
can atomically drain an expired, non-draining private registration and insert a
fresh one when no other registration is live. This requires the installation's
Local owner. The private listener closes old Connector streams and pins each
new admission to the current registration. No route, key grant or outstanding
call moves to the new registration. The Connector retains its execution and
native owner while reconnecting through normal authentication. A deliberate
drain still takes the full [shutdown path](conversation-web.md).

Every component admission captures its current owner tuple before preparing the
local stream. `PreparedComponentConnection` contains a Repository-issued new
Connection ID, captured expected owner and authenticated target/credential digest;
its fields cannot be constructed from request assertions. Only after the local
stream is ready does admission compare that exact captured tuple under the target
lock. Missing-row insertion is conditional too. A concurrent winner makes the
other attempt conflict; there is no internal re-read/overwrite loop. A genuinely
new reconnect is a new admission attempt.

For Cloud, the current binding and route slot belong to the Computer. A Local
Computer uses one binding and route slot per Agent, both in Standalone and on a
connected Mac. Each slot binds the active execution, Connector session and exact
Control connection. Closing, renewing or replacing one Local route leaves the
other slots available. A connected Mac also requires the exact server account
session, active Team membership and current execution. A Computer route alone
cannot select one Agent on a shared Mac.

```mermaid
sequenceDiagram
  participant C as Component-facing handler
  participant S as Application service
  participant D as Product DB
  C->>S: Authenticate and prepare admission
  S->>D: Capture exact current owner
  D-->>S: Owner tuple or absent
  S-->>C: Private prepared context and new Connection ID
  C->>C: Prepare bounded local stream
  C->>S: Admit prepared context
  S->>D: Compare captured owner and current authority
  D-->>S: Winner or explicit conflict
  S-->>C: Activate winner or discard losing stream
```

## Credentials, Renewal and Frame Checks

Kubernetes and Docker Providers are external trusted processes, including
third-party-operated processes. SYSTEM is an owner-admission category, not a
requirement to colocate with the backend. Neither Provider receives the product
database configuration or installation encryption root. Native IO belongs to
the Provider; route, immutable substrate/daemon binding, reservation, evidence
and retirement transactions belong to the server behind authenticated Control.

Provider Hello declares its exact substrate and native scope. Kubernetes scope
is its managed namespace; Docker scope must match its immutable bound daemon.
Unknown/mixed kinds or scopes fail admission rather than being interpreted as
Kubernetes identities. This check does not attest the remote daemon atomically
or authorize another connection to reuse a prior successful source check.

Computer Provider operations lock Provider then route then shared Control.
Computer Connector operations use the existing Computer/session lock, then route
and shared Control; they do not lock or require a live Computer Provider. Both
check the exact current Control/Connection ID, route credential, non-draining live
Control, live route and currently authorized component credential using DB time.
The shared Control lock fences drain/renewal without serializing unrelated
components. No network IO runs inside these transactions.

Provider keys use current or still-valid immediately previous authority.
Connector admission requires an operational key, not its reusable bootstrap key,
and a current nonretired execution/session outside terminal deletion. The schema
binds route, session, execution and Computer consistently. Refresh permits the
original previous-key stream only within its fixed overlap. A new current key
needs a new connection to replace that route's stored credential. Bootstrap
re-exchange and session revocation withdraw old routes immediately.

Heartbeat renewal cannot revive an expired connection. Exact close checks cannot
clear another connection, session or Control's replacement. Frame/dequeue
verification performs current authority checks without extending heartbeat
expiry; a previous successful verification is not a reusable effect permit.
Application services expose prepared-context admit/verify/renew/close operations
without forwarding user/owner credentials to components.

Internal route resolution returns only an eligible current route and Control
endpoint; no expired, drained or revoked route is returned as permission to
dispatch. It is still a snapshot: the receiving boundary must verify exact
current identities before forwarding or accepting each frame. These operations
do not promise atomicity between DB authorization and an external effect.

## Validation Boundary

Shared real SQLite/PostgreSQL fixtures exercise concurrent admissions against a
captured existing Provider owner and an absent Connector owner. Exactly one wins.
They cover delayed heartbeat/close, replacement, drain of an old Control,
connection/Control expiry, non-resurrection, route credential overlap/re-exchange,
revocation and Connector operation while the Provider key is revoked. Service
fixtures cover generated opaque IDs, private prepared admission, losing-context
conflict, endpoint validation and verification without implicit lease renewal.
This does not establish two-Control network routing, component streams, memory
transport equivalence, Kubernetes effects or browser lifecycle behavior.

## Connections

- [Computer schema and native identities](computer-storage.md) — Durable Computer state records authority, exact resource identity and cleanup obligations; schema records do not themselves perform external effects.
- [Control admission, streams and calls](computer-control-rpc.md) — Control separates public component authority from trusted peer delivery. Streams and exact-call correlation do not form a durable transport log.
- [Execution-bound Connector credentials](connector-credentials.md) — A Connector session belongs to one execution. Bootstrap recovery, operational refresh and revocation have different permissions and retained results.
- [Owner-scoped convergence and restoration](reconciliation.md) — Current Connector owners take precedence; reconciliation observes exact resources and advances only authorized, known-unsent work.

## References

- [`rust/crates/persistence/src/directory.rs`](../../../../rust/crates/persistence/src/directory.rs)
- [`rust/crates/persistence/src/connector_keys.rs`](../../../../rust/crates/persistence/src/connector_keys.rs)
- [`rust/crates/service/src/computers.rs`](../../../../rust/crates/service/src/computers.rs)
