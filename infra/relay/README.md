# Relay deployment boundary

Build with `cd rust && cargo build --locked --release -p chapchoo-relay --bin chapchoo-relay`.
Run one role per process under a supervisor. Set `CHAPCHOO_RELAY_LISTEN`
to a dedicated loopback socket address such as `127.0.0.1:7041`. The
process refuses wildcard and externally reachable bind addresses. Give
each role access only to its own input files. The settings below share
the `CHAPCHOO_RELAY_` prefix.

| ROLE | Required settings |
| --- | --- |
| self-hosted | LISTEN only. No entitlement authority or hosted server connection. |
| official | LISTEN, AUDIENCE_FILE (32 raw bytes identifying the service), VERIFY_FILE (32 raw Ed25519 public key bytes). |
| issuer | LISTEN, the same AUDIENCE_FILE, SIGNING_FILE (Ed25519 PKCS#8 DER), VALIDITY_SECONDS (positive integer). Keep signing material off forwarding hosts. |

The issuer verifies possession of an installation key. It issues grants
without billing or a commercial eligibility policy. Terminate public TLS
at a separate issuer origin and restrict the private signing file to the
issuer process. Never forward account cookies or log admission metadata.

Use a separate nginx prefix per service. Place the certificate chain and
private key under that prefix as tls.crt and tls.key. Render
[the template](nginx.conf.template) by replacing @LISTEN@ with the TLS
listener address and @MEMBERS@ with one line per local backend such as
`server 127.0.0.1:7041 max_fails=0;`. Validate with nginx -t using that
prefix. Share one membership view across every worker. Do not balance
independent sets of loopback backends behind a second load balancer.
The proxy hashes each RPC by opaque route, including discovery and
renewal. It never retries a stream on a different member.

Before changing membership, stop new traffic to the previous view, send
SIGTERM to drain its brokers, then activate the new view. Retire previous
connections before releasing the replacement. Endpoints must register
again, discover a fresh binding and repeat inner authentication. Each
member admits at most 1024 pending challenges and 1024 live lanes. Each
direction forwards at most 16 KiB per data frame. Updated endpoints and
brokers negotiate replacement of individual Relay.Open calls every 35
seconds. They can also resume after a shorter proxy cutoff. Keep the
opaque route and binary gRPC metadata intact across calls, including
x-chapchoo-segment-bin. Treat this header as sensitive and exclude it
from access logs. No special long-lived request timeout is required
for this mechanism.

The same replica must retain the binding. Each side can reattach within
ten seconds. Bounded, in-memory windows hold up to eight unconfirmed
encrypted frames per direction per hop. A restarted broker cannot restore
them. Upgrade the broker and both endpoints for continuity on both legs.
Older peers still work with one call per endpoint and fall back to normal
channel recovery when that call ends.

Each minute, brokers report aggregate admission, expiry, binding
miss, disconnect and match wait counters on stderr. Backend HTTP/2
keepalive uses a 30-second interval with a 10-second timeout. Ingress
stream inactivity limits are one hour. Exercise edge-specific idle and
drain limits before releasing an installation.

With nginx on PATH, run
`cargo test --locked -p chapchoo-relay --test ingress -- --include-ignored`
from rust/. This starts disposable processes on loopback with generated
TLS and signing keys. It does not contact a deployed relay.
