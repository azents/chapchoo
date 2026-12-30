# chapchoo

An independent, channel-first agent project being built alongside Azents.

The General app manages accounts, teams and private Agents. Each Agent has a
persistent Chat backed by its selected Codex authentication and Computer. Chat
supports conversation history, approvals, work controls, and file exchange on
eligible Hosted Computers. Agents can use configured external MCP tools through
Codex App Server. The installation Admin app manages onboarding and settings
and provides Provider and Computer inventory.
See the [Chapchoo Spec Wiki](docs/chapchoo/spec/index.md) for current contracts.

The backend separates Client, Admin and Control service groups. Independent
Computer Provider and Connector processes manage execution with Kubernetes
and Docker. The channel-first direction is broader than today's private Agent
Chat.

## Development start

Prerequisites include Node.js 24, the pinned pnpm and Rust toolchains, Python 3.14
and uv. The Rust backend runs on Linux. On macOS, use Docker for the Linux backend
and run the web development servers on the host.
Account/product use also requires an explicitly prepared SQLite or PostgreSQL
database and the installation's fixed key. Computer provisioning additionally
requires explicit operator-owned namespace/image/credential policy; no cluster is
created merely by starting the web app.
Docker Providers instead require an explicitly reachable selected daemon and a
container-to-Control network route. They never install/start Docker/Desktop,
switch contexts or replace missing saved data. Follow the
[local backend setup](docs/development/backend.md#local-backend-and-operator-commands)
before starting the web apps.

```sh
uvx pre-commit install
bash scripts/install-apple-hook.sh
pnpm install --frozen-lockfile
CHAPCHOO_BACKEND_URL=http://127.0.0.1:50051 \
  pnpm run dev --filter=@chapchoo/web --filter=@chapchoo/admin-web
```

Open <http://localhost:3003> for General and <http://localhost:3004> for Admin.
Both development servers above use the same backend listener serving both
groups. With separate listeners, give each app its corresponding backend URL.
Keep fixed keys, first-admin proof and scoped Provider owner credentials out of
tracked files, arguments, logs and chat. Preserve the original installation key
with its data.
The [development guides](DEVELOPMENT.md) cover tooling, component setup,
desktop packaging and verification. The [native iOS guide](docs/development/ios.md)
covers Xcode setup, Swift checks, simulator tests and release artifacts. iOS
contributors and coding agents start with the [Swift workspace rules](swift/AGENTS.md).

[The Helm chart](infra/charts/chapchoo/README.md) packages reusable explicit
configuration, not private infrastructure. Source/synthetic acceptance and live
Kubernetes/storage/CNI/TLS gates are distinct; no merge or deployment is implied
by a passing local test.

## Provenance

Repository-local skills, coding conventions, Claude/Codex hooks, documentation
tooling, frontend configuration, and theme are adapted from
[azents/azents](https://github.com/azents/azents) at
`e71f614e2a8131b3db3fab7d0152c462b2447216`.
The original MIT notice is preserved in [LICENSES/azents-MIT.txt](LICENSES/azents-MIT.txt).
The skill-creator package retains its own license.

This is an independent implementation, not a copy of the Azents service or its
data. Inherited service-specific skill examples apply only when their target
actually exists in this checkout.
