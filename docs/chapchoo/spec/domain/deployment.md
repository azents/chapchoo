---
title: "Helm and Argo deployment boundaries"
---

# Helm and Argo deployment boundaries

The public chart composes workloads and explicit prerequisites; offline rendering does not prove a live rollout or substrate cleanup.

## Chart and controller lifecycle

`infra/charts/chapchoo` configures a combined Client/Admin/Control union or
independently scalable group deployments, independent webs and private ClusterIP
RPC Services. General/Admin service ports 50051/50052 target the selected named
gRPC listener; Control has its own Service. Network peer 50053 is a separate
internal-only listener/Service, never a public Ingress. One external PostgreSQL
authority and preexisting Secret references are required.
The chart does not create database/key Secrets or provision a database. Web
configuration contains selected listener/public/backend settings and optional
peer public web navigation metadata. Public URL
paths directly determine Ingress and health paths; images contain no selected
deployment path. Artifact execution, not a declaration, verifies portability.

## Client change delivery

A single combined backend uses process memory by default. Split or replicated
backends must share Redis for [Client changes](account-rpc.md#client-changes).
When running a partial `serve --groups` union directly, provide
`CHAPCHOO_CHANGE_REDIS_URL`. Only an installation with exactly one backend
process can declare that constraint explicitly with `--single-backend` to
use memory for a restricted service union. The chart requires `backend.changeRedisSecret` with key `redis-url` in those
topologies. Each backend receives `CHAPCHOO_CHANGE_REDIS_URL` and must reach
subscription readiness before startup completes. The web apps and prepare Job
do not receive this value.

Redis Pub/Sub topics are scoped to the installation fingerprint. Each live
publisher announces a random epoch and sends sequenced hints and heartbeats.
Subscribers register before discovering publisher channels and wait for a
baseline from each. Gaps, lag or missing heartbeats invalidate subscriptions.
A returning publisher also forces reconciliation. Recovery works with an empty
broker. Writers check publisher readiness and a recent heartbeat before
committing visible changes. An uncertain commit invalidates subscriptions.
Fresh discovery waits out the last possible three-second writer lease while
processing live frames. Before a new watch reports readiness, SQLite's
immediate transaction or a PostgreSQL transaction lock on the installation
identity table waits for already admitted writes to settle. Concurrent
writers share the lock. This barrier stores no events.
No application history or credentials belong in change frames. There
is no switch to process-local delivery on a Redis failure.

## Standalone relay processes

The independent relay binary accepts only loopback connections behind an
HTTP/2 TLS ingress. Each placement, admission and renewal call routes by
the same opaque identifier. A replica matches one phone stream to the
current host binding, enforces grant validity on both directions when
configured for official service and retires the pair on terminal disconnect.
The self-hosted role has no issuer. The issuer process holds signing
authority separately. Relay placement is volatile and does not confer
account access. The chart does not install or provision these roles.

### Replacing a relay stream

The [broker](../../../../rust/crates/relay/src/broker/handoff.rs) and each
endpoint independently negotiate recovery on the initial Relay.Open.
A healthy call stays open. The [Mac](../../../../rust/crates/relay/src/segment.rs)
and [iPhone](../../../../swift/apps/chapchoo-ios/Sources/Features/Connections/RelayCarrier.swift)
retry an interrupted negotiated call for up to ten seconds. An endpoint
proves its private key and supplies a higher generation, the same route
and the cumulative received count. A stale call cannot advance or detach
its successor. Legacy legs use one call and retire on disconnect.

The default broker keeps state in process. With a shared volatile Redis
service, [any broker](../../../../rust/crates/relay/src/broker/pool.rs) in
the pool can handle each placement, renewal, initial open or reconnect.
The two legs can live on different processes. [Atomic transitions](../../../../rust/crates/relay/src/broker/pool.lua)
compare the current binding and generation on every transfer. Data and
its admission count advance together. Pub/Sub wakes a peer to read its
queue. Each leg refreshes its own twelve-second lease every second, so
a missed notification is recoverable and a lost process leaves bounded
state. Observed disconnects set a ten-second deadline for that leg.
The earliest leg deadline or grant expiry ends the route. A draining
replica gives negotiated legs the same chance to reconnect elsewhere.

Each direction tracks accepted encrypted frames and keeps at most eight
unconfirmed frames in its [send window](../../../../rust/crates/relay/src/segment.rs).
Acknowledgements cover admission to the surviving byte stream. They do not
establish delivery of an account operation. On replacement each sender trims
the confirmed prefix and sends the remaining ciphertext in order. Inner
TLS, pairing proofs, Client subscriptions and in-flight RPCs stay on the same
socket. No account operation is submitted again by this mechanism.

A mismatched binding, invalid offset, expiry, loss of the selected
store or missed grace period requires a fresh channel. Empty Redis
accepts new registrations. A configured pool never switches to isolated
memory during a Redis outage. The Mac still owns device removal
and account authorization. See [iOS recovery](ios-delivery.md) for rebuilding
a verified connection after the inner channel ends.

The [Standalone host](../../../../rust/apps/desktop/src/standalone/remote/lifecycle.rs)
uses `https://relay.chapchoo.com` and `https://entitlements.chapchoo.com` for
official access. Build the Mac client with `CHAPCHOO_RELAY_VERIFY_KEY` and
`CHAPCHOO_RELAY_AUDIENCE` (each 32 bytes in unpadded base64url). Only the
public verification key belongs in the application. Without these values
official access is unavailable. An operator-provided HTTPS relay origin
works independently. The [pairing registry](../../../../rust/crates/relay/src/pairing.rs)
binds registrations to the installation key and Local account. It is separate
from the grant cache. A grant cannot authorize an account request.

See the [operator contract](../../../../infra/relay/README.md) for inputs,
drain sequence and the disposable ingress check. The check exercises
local TLS termination, replacement and renewal. Production ingress and
device behavior require separate qualification.

## Preparation

A single fixed-name prepare Job uses both native Helm pre-install/pre-upgrade
weight-10 and Argo PreSync wave-10 annotations. It depends only on preexisting
DB/key Secrets, not later ConfigMaps, ServiceAccounts or same-app Sync Secrets.
It has a finite deadline, no retries/restarts or service-account token, and
before-creation/success cleanup; failure evidence is retained. Applications do
not run migrations. Termination grace is at least30s. Argo acceptance requires a
full application sync: selective resource sync does not execute hooks.

Optional ingress-nginx external RPC edges require explicit TLS/HTTP2 settings
and distinct General/Admin hosts. Internal plaintext is a trusted network hop,
not end-to-end TLS. Public web URLs require HTTPS. A rendered Ingress is not
proof of certificate, metadata/trailer or product behavior. Image rollback does
not roll back database schema or committed data; arbitrary zero downtime is not
promised. Examples under `testenv/chapchoo` do not authorize a cluster write.
The chart rejects a gRPC catch-all sharing the same ingress class, host and root
path with an enabled web route. Different web prefixes remain valid, including
General `/` and Admin `/admin` on one host.

### Desktop Client discovery

The Desktop app exposes **Add server** in the server rail and in Settings,
including with the Agent sidebar collapsed. Adding a server starts with
verifying its installation address.

General Web serves `GET /api/client/connection` beneath its configured public
mount. The route is anonymous and non-cacheable. It provides the product
identifier, descriptor version and the explicitly published Client API origin.
An absent or unusable origin returns an unavailable result. The private General
Web backend target and the Admin listener never supply that value implicitly.

Set `CHAPCHOO_DESKTOP_CLIENT_API_URL` on the General Web deployment, or
`desktopClientApiUrl` in the chart. The chart publishes the setting only to
General Web. Operators provide the HTTPS origin and route its Client gRPC
methods with HTTP/2 and status metadata. The origin can use a combined or a
separate Client deployment. For local development, a loopback installation may
publish a loopback HTTP API address.

The native verification command requires a compatible descriptor, password
login capability, and typed anonymous rejections from the Client
`TeamManagement.ListTeams` and `Conversations.ReadMessagePage` methods.
Admin's common Authentication API does not satisfy Client verification. Production addresses require HTTPS. Deliberate
local checks require both addresses to use loopback and the desktop launch
environment to enable local HTTP.

General Web can also declare `controlApiUrl` for Mac Agent hosting. Configure
`CHAPCHOO_DESKTOP_CONTROL_API_URL` or the chart's `desktopControlApiUrl` with the
public component origin. It can share the Client origin. The desktop checks
the advertised origin against its verified installation and probes Connector
authentication, connection, capture and server tools without credentials.
The account session stays on Client. A working Control publication enables
This Mac in creation. PeerRelay stays on the private peer listener.

### Client installation identity

Database preparation creates a random 16-byte public fingerprint in SQLite
and PostgreSQL. Readiness requires the stored value. Processes serving the
same database return the same fingerprint through the anonymous
`chapchoo.accounts.ClientInstallation/GetFingerprint` RPC in the Client
service group. A database restore that retains installation metadata also
retains the fingerprint. Client authentication and RPC authorization remain
independent of this identifier.

### Computer component deployment

The peer ingress NetworkPolicy permits only this release's backend server
workloads on 50053; actual CNI denial/enforcement is a live release gate, not a
rendering result. Component/public gRPC remains a separate authenticated boundary.
There is no required shared system-owner Secret. Explicit
`kubernetesProvider.enabled: true` defaults to a chart-wired ServiceAccount
binding and dedicated authentication-audience token. Only Control-containing
workloads receive TokenReview authority and its API token; the Provider retains
its separate native namespace permissions.

The optional Computer Provider is independent of Control replicas, defaults to
one replica/Recreate, and inherits the backend binary image by default.
Provider identity/name, image/resource/storage policy and a separate managed
namespace have coherent defaults. The default namespace is created with
Helm keep/Argo prune-delete protection; an explicitly selected preexisting
namespace remains an advanced deployment responsibility. Namespaced Role/Binding grants Pod get/list/watch/
create/delete and PVC/Secret get/create/delete, with a distinct token-free
execution ServiceAccount. No product DB/root environment is provisioned to this
process. Namespace Secret get still grants visibility to all Secrets in that
namespace; operators must isolate managed resources from backend credentials.
Default replica count is not quiescence proof. Bootstrap credentials are created
through the actual Provider's acknowledged resource flow, not Helm templates.

Selecting protected bootstrap authentication instead of the SA default creates
a finite server-side issuer Job using the already supplied root Secret. Its
idempotent installer creates/validates a retained immutable Provider credential
Secret and never exposes the root to the Provider. Default SA and disabled
Providers do not render this issuer. Docker Provider Helm deployment and
network Trust are not provided. See [Provider authentication](provider-authentication.md)
and the chart README for advanced external-Control prerequisites.

See [Computer Control RPC](computer-control-rpc.md),
[Kubernetes boundaries](computer-kubernetes.md) and
[owner/operator web](computer-web.md). Live resource retirement, original PVC
contents, policy enforcement and component TLS require approved disposable
prerequisites and are not established by offline/synthetic tests.

## Deployment secret clarification

`CHAPCHOO_SECRET_KEY` and chart `secretKey` replace the prior configuration name
without a fallback alias. Preserve the existing key bytes; crypto derivation and
DB binding are unchanged. Home's PASSWORD is the sole external DB secret input;
its ExternalSecret template creates both password and escaped postgres-url.

The default chart also owns first-admin proof bootstrap (Design37/M44), distinct
from schema preparation. Hook SA/Role/Binding at-30 authorize a finite Job at-20;
prepare remains-10. Bootstrap uses only namespace/name/field and a projected API
token, never the DB/root key. It gets the one named Secret, creates if absent,
validates/reuses existing or concurrently created material and never overwrites.
RBAC grants named get and namespace Secret create, not list/update/patch/delete;
create cannot be restricted to one resourceName by Kubernetes RBAC. Backend/web
pods without Control and schema prepare retain no API token; the Computer Provider uses its own
namespaced authority described above. Secret values do not appear in rendered
manifests/logs and survive hook/release deletion. Explicit existing setup Secret
configuration skips bootstrap. The backend image includes a pinned official
kubectl1.35 client; compatible Kubernetes server version is required.

The setup proof is not an Infisical prerequisite in Home. Authorized operators
retrieve it privately after bootstrap for the first Admin setup; DB consumption
still prevents reinitialization. Live bootstrap/API authorization and deployment
remain separately unexecuted until publication and activation approval.

## Hosted Chat attachment storage

`chatAttachments` configures a private S3 endpoint for Client and Control.
Provide a TLS endpoint, region, bucket, attachment prefix, and an existing
Secret containing `access-key-id`, `secret-access-key` and, when applicable,
`session-token`. Do not place credential values in Helm values. Keep
`chatAttachments.admission` false until the cooperating Web, backend, worker
and chosen saved-volume execution are qualified together: supported Docker or
the [qualified Kubernetes profile](computer-kubernetes.md#attachment-mount-qualification). With
storage still configured, disabling admission is a write freeze for new
attachments, not shutdown of reads, pickup, settlement, or retirement.

The chart projects the same public environment overrides into Client, Control
and Admin. Only the consumers receive S3 Secret references. A separate Admin
gets a comma-separated list of private environment field names in
`CHAPCHOO_ATTACHMENT_DEPLOYED_PRIVATE_FIELDS`; an explicit empty list means
there are no private overrides. For a manual split deployment, project the
same public values and declared private field names from the same deployment
source; supply no S3 credentials to Admin. Missing or malformed declarations
or local private overrides make the separate Admin's Blob fields read-only.
The projection is not an observation of other processes' live environments.

`chatAttachments.sessionTokenSource` defaults to `admin`. Admin can enter or
clear the stored token in this mode. Select `secret` to require the
`session-token` key on consumers and lock the field in Admin. Long-lived S3
credentials use `admin` with an empty stored token.

Changing the deployment's field ownership across independent workloads is a
coordinated deployment change, not an ordinary Admin edit. Keep new attachment
admission off. Before changing ownership, remove access to and drain the Admin
RPC instances (including any direct RPC access); for a combined process this
also drains its other roles. Roll Client and Control with the new declaration's
inputs, confirm all old consumer instances stopped, then restore Admin RPC
only with the matching projection. Verify source and writeability without
printing credentials before reopening Admin access and keep admission off
until qualified. This procedure does not require moving or deleting stored data
and does not provide automatic mixed-generation detection. Roll the Admin Web
decoder that supports unknown ownership before a backend can report it; reverse
that order on rollback if the earlier Web decoder cannot represent it.

The Hosted S3 client checks the resolved HTTPS origin against the
deployment-configured endpoint before signing and again before transmission.
Deployment still supplies DNS, proxy routing and TLS trust.

Client and Control resolve committed Admin-owned settings for subsequent
storage operations without a restart. Environment presence still wins per
field, including an empty or invalid override. In particular, the chart
projects `chatAttachments.admission` as a deployment override. Consumers
require a valid effective connection to the recorded location; an incomplete,
invalid or different selection cannot redirect ongoing or retained work.
One in-flight storage operation keeps its exact selected connection for
transfer and settlement. A later operation can use new credentials for the
same location. New writes also recheck current effective admission at the
applicable acceptance boundary; accepted receipts and cleanup do not become
new work.

On a fresh installation with a complete and valid deployment connection,
the existing Client maintenance worker
automatically checks the new location and records the binding even while new
admission is off. It does not create the bucket or persist the environment
settings. Saving an incomplete or Admin-only connection does not trigger
that first binding. The consumer needs `ListBucket` only for the probe under
`<prefix>/pending/connection-check/` and `<prefix>/previews/connection-check/`.
This read-only check does not qualify write, read or deletion of objects. Check
the Client's redacted initial-connection diagnostic if binding does not occur.

For upgrades from versions that can write Hosted attachments without checking the
binding, stop and verify drain of all such Client and Control processes before
the first binding. Do not allow mixed attachment writers during this transition;
empty object tables do not prove old work was fenced. If any unbound location
has retained object or retirement evidence, automatic binding refuses it. Keep
the former location and its data intact until a verified migration is supported.

Do not change the store, bucket, or prefix once attachment ownership exists.
Copying keys is not a cutover: destination object versions may differ. A
future cutover must fence ownership changes and all storage workers, settle
every issued mutation, verify each live representation by length and digest,
and commit the verified source-to-destination version mapping before any
reader or worker uses the destination. Do not run otherwise. Same-location
credential rotation does not change representation identity.

## Chat push delivery

Hosted Client processes can publish iOS alerts directly through APNs or use a
compatible HTTPS forwarder. They advertise only routes configured for the
app topic and APNs environment. A configuration without a matching route
still supports Chat, unread counts and permission requests.
Admin Server Settings controls whether configured remote delivery is enabled.
`CHAPCHOO_PUSH_ENABLED=true` or `false` overrides that policy at deployment.
Admin shows the effective setting and locks the control during an override.
Changing the saved policy retires queued remote alerts so enabling delivery
does not release alerts generated while it was disabled.

Take a database backup before upgrading to the notification schema. Keep the
current binary and disable remote delivery if the incident only affects push.
Older binaries reject the newer schema. For a binary rollback, restore the
matching pre-upgrade database from backup. The notification down migrations
remove delivery state, read positions and mute preferences.

| Route | Operator configuration |
| --- | --- |
| Direct APNs | `CHAPCHOO_APNS_KEY_FILE`, `CHAPCHOO_APNS_TEAM_ID`, `CHAPCHOO_APNS_KEY_ID`, `CHAPCHOO_APNS_TOPIC`, `CHAPCHOO_APNS_ENVIRONMENT` and `CHAPCHOO_PUSH_SENDER_SEED_FILE` |
| HTTPS forwarder | `CHAPCHOO_PUSH_FORWARDER_ORIGIN`, `CHAPCHOO_PUSH_FORWARDER_TOPIC`, `CHAPCHOO_PUSH_FORWARDER_ENVIRONMENT`, `CHAPCHOO_PUSH_FORWARDER_CREDENTIAL_FILE` and `CHAPCHOO_PUSH_SENDER_SEED_FILE` |
| Optional embedded gateway | Direct APNs settings plus `CHAPCHOO_PUSH_GATEWAY_LISTEN`, `CHAPCHOO_PUSH_GATEWAY_SENDER` and `CHAPCHOO_PUSH_GATEWAY_CREDENTIAL_FILE` |

The environment is `development` or `production`. The sender seed file
contains 32 raw bytes. The paired gateway credential files hold the same
canonical, random, base64url bearer. Only the originating service holds the
sender seed used by the recipient to authenticate this route. The gateway
binds its credential to the configured forwarder choice ID advertised in
`ListNotificationDeliveryChoices`. A separate gateway origin must be HTTPS.
The embedded gateway accepts explicit loopback sockets behind an HTTPS proxy.
For Kubernetes, `pod:8080` selects the Pod address from `POD_IP` and requires
network isolation to the operator's HTTPS controller. Wildcard listeners
are rejected.
There is no built-in active official endpoint.

The gateway exposes the versioned `/v1/push/enroll`, `/v1/push/bind`,
`/v1/push/deliver` and `/v1/push/revoke` routes. iOS sends the provider token
directly to the selected service and receives an opaque grant. The sender
authenticates separately before binding, delivering or revoking that grant.
The gateway bounds request sizes, expires unused enrollments, limits delivery
per destination and stores provider tokens encrypted. It forwards only the
sealed preview and generic APNs routing and presentation metadata.

In Helm, `push.existingSecret` and `push.topic` enable direct publishing on
Client or combined Pods. The enabled configuration requires all selected
Secret entries at Pod startup. With `push.gateway.enabled`, the ClusterIP
Service targets the backend directly. A NetworkPolicy restricts that port to
controller Pods matching both the configured namespace and Pod labels.
See the [chart configuration](../../../../infra/charts/chapchoo/README.md#ios-push-notifications)
for key formats and rollout checks.

A Mac owner can authorize a forwarder for paired phones by configuring
`push-forwarder.json` in the Mac app's local installation data directory.
Its fields are `origin`, `application_id`, `environment`,
`sender_seed_file` and `credential_file`. Secret paths are absolute and point
to owner-managed files. The Mac reads the configuration when its paired
connection service starts and checks the live pairing registry before
handing off each event.

## Connections

- [Linux artifacts and image assembly](account-delivery.md) — Build owners produce deployment-neutral inputs; packaging validates and assembles those exact artifacts without rebuilding them.
- [Foreground process ownership and health](runtime-process.md) — The composition root owns admission, startup and shutdown of its selected backend and web processes. A successful cleanup submission is not completed shutdown.
- [Snapshot publication and downstream handoff](snapshot-publication.md) — A Snapshot publication binds architecture artifacts, image digests and source/run identity. Downstream deployment owns its own activation and data prerequisites.
- [Control admission, streams and calls](computer-control-rpc.md) — Control separates public component authority from trusted peer delivery. Streams and exact-call correlation do not form a durable transport log.
- [Kubernetes resource and retirement contracts](computer-kubernetes.md) — Supported Kubernetes SDK operations validate original resource identities and ordered terminal evidence, without equating a delete response with retirement.
- [Verification layers and release evidence](acceptance.md) — Each test layer establishes a specific owned contract. Synthetic SDK bytes, real Engine acceptance, browser journeys and live cluster rollout are different evidence.

## References

- [Relay service](../../../../rust/crates/relay/src/bin/chapchoo-relay.rs)
- [Placement and transport](../../../../proto/chapchoo/relay.proto)
- [TLS ingress acceptance](../../../../rust/crates/relay/tests/ingress.rs)

- [`infra/charts/chapchoo`](../../../../infra/charts/chapchoo)
- [`testenv/chapchoo/argocd-example.yaml`](../../../../testenv/chapchoo/argocd-example.yaml)
- [`scripts/check-chart.py`](../../../../scripts/check-chart.py)
