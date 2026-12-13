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
prefix. The template preserves the route header and disables transparent
proxy retries. Ordinary HTTP/2 load balancing works with a shared pool.

## Choose the placement store

- One process needs no external service. Its memory holds all route state.
  For independent memory workers keep the template's consistent hash and
  stable membership. Replacing a memory worker loses its sessions.
- To allow any replica to take over, set `CHAPCHOO_RELAY_REDIS_URL` on
  every broker to the same private Redis service. Use a dedicated volatile
  store without persistence or eviction. Keep its URL secret and use TLS
  over untrusted networks. The pool uses RESP3, Lua scripts and Pub/Sub.
  Budget one connection per live leg plus short-lived placement requests.
  Use the same role and verification policy on all pool members.
  No session affinity, extra proxy or special timeout setting is required.
  The template's hash directive is optional in this mode.
- Drain existing sessions when changing stores. Do not mix independent
  memory workers with a shared pool. A store outage can interrupt service.
  After state loss endpoints register again and verify a new channel.

## Recovery

Keep `x-chapchoo-route` and binary gRPC metadata intact. Exclude admission
headers and `x-chapchoo-segment-bin` from logs. Healthy streaming calls
remain open. Upgrade both endpoints and the broker to resume either leg.
Legacy endpoints retain single-call behavior. After an interruption each
upgraded endpoint can reattach for ten seconds. A crash without a detach
leaves a twelve-second lease refreshed once per second. Grants still expire
on schedule. Send SIGTERM to drain a pool member before stopping it.

Each store admits up to 1024 pending challenges and 1024 routes.
Each hop retains up to eight unconfirmed 16 KiB encrypted frames per
direction. The broker uses HTTP/2 keepalive every 30 seconds with a
ten-second timeout. The sample ingress uses one-hour inactivity limits.

Run `bash scripts/check-change-loss.sh` with Docker available to exercise
cross-replica recovery using disposable Redis.

With nginx on PATH, run
`cargo test --locked -p chapchoo-relay --test ingress -- --include-ignored`
from rust/. This starts disposable processes on loopback with generated
TLS and signing keys. It does not contact a deployed relay.
