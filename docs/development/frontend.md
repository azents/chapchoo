# Web Frontend

## Development and checks

The General and Admin web apps use the same frontend foundation as Azents: Next.js App Router,
React, TypeScript, Mantine and the shared UI theme, bundled Pretendard/Geist Mono fonts, cookie/header-based
next-intl localization, pnpm workspaces, Turborepo, ESLint, Prettier, and Storybook.
The initial dependency ranges and pinned Next.js version come from the recorded
upstream snapshot.

```sh
pnpm install --frozen-lockfile
CHAPCHOO_BACKEND_URL=http://127.0.0.1:50051 \
  pnpm run dev --filter=@chapchoo/web --filter=@chapchoo/admin-web
pnpm run format:check
pnpm run lint
pnpm run typecheck
pnpm --filter @chapchoo/web test
pnpm --filter @chapchoo/admin-web test
pnpm --filter @chapchoo/ui test
pnpm --filter @chapchoo/web-core test
pnpm --filter @chapchoo/testenv test
pnpm run build
pnpm run build-storybook --filter=@chapchoo/web
pnpm run build-storybook --filter=@chapchoo/admin-web
pnpm --filter @chapchoo/e2e exec playwright install chromium
pnpm --filter @chapchoo/web test:components
pnpm --filter @chapchoo/admin-web test:components
```

The repository root owns the pnpm workspace, lockfile and Turbo task graph.
It includes `typescript/apps/*`, `typescript/packages/*` and `testenv/chapchoo`.
Run the commands above from the repository root.

Both Next apps ship one standalone server per app. Next combines the file
traces for all routes in that server. The dynamic Node `/health` route
includes the custom entrypoint, configuration and Next runtime once for
the entire app. When changing that route, verify that each standalone
tree still contains `typescript/apps/<app>/server.mjs` and can serve
`/health` with runtime configuration.

CI's existing `browser-e2e` job consumes the native build's x86-64 archive and runs
the core journeys once. The reusable native workflow only builds; it has no E2E
or runtime acceptance steps. Local E2E can still assemble source for development.

Workspace lint/typecheck, dev and Storybook commands build their library
prerequisites first. Turbo restores emitted `dist`/Next outputs from its cache;
deployment configuration is read only by running listeners. Development passes only
the explicit public URL, listener and backend client settings to app commands.
This does not pass database/root/bootstrap credentials into a web process.

General uses port 3003 and Admin uses port 3004. The combined development
command above assumes that port 50051 serves both Client and Admin. Storybook
uses port 6006 for General and 6007 for Admin.

```sh
pnpm run storybook --filter=@chapchoo/web
```

General renders account/password and personal/team journeys. Admin renders
initial administrator setup, administrator login, and signup/reset link management.
Both use `@chapchoo/ui` for the selected shared theme and controls, and
app-owned tRPC adapters backed by `@chapchoo/web-core` and generated Node gRPC.
Both apps support `en-US`, `ko-KR`, `ja-JP`, and `fr-FR` without locale URL
segments. Signed-in rendering uses saved account display preferences. Visitors
use explicit display choices, then browser-derived values, then installation
defaults. See [display settings](../chapchoo/spec/domain/display-settings.md).
Storybook renders the same theme and translation providers with static fixtures.

## Independent design references

`@chapchoo/design-reference` is a separate React/Vite Storybook on port 6008:

```sh
pnpm run storybook --filter=@chapchoo/design-reference
pnpm run build-storybook --filter=@chapchoo/design-reference
pnpm run check:design-boundaries
```

See its [authoring and promotion guide](../../typescript/packages/design-reference/README.md).
It holds general cross-platform references, local experiments and non-web
representations, not app functional tests or UI QA. Common UI owns the promoted web theme/assets and is reused by reference. See root [DESIGN.md](../../DESIGN.md) for visual design context and the
reference package guide for its current catalog.

## Runtime configuration and browser acceptance

Each web app reads configuration only through `src/config/index.ts`.
`CHAPCHOO_PUBLIC_URL` supplies the exact public origin/path (defaults:
`http://localhost:3003` and `http://localhost:3004`). One deployment-neutral build
can run at root or a different mount without rebuilding. `CHAPCHOO_WEB_HOST` defaults to `127.0.0.1`; local HTTP requires a
loopback public host and listener. Remote public URLs require HTTPS.
`CHAPCHOO_BACKEND_URL` is required in each app and selects its corresponding
Client or Admin backend listener. HTTPS backend calls use
normal CA/hostname verification. Node apps never receive the installation key,
database URL or setup proof through their ordinary configuration.

Browser calls use POST and exact configured Origin admission, one operation per
request, no automatic retry and distinct HttpOnly cookies. SSR authenticates
read-only. See [the account web Spec](../chapchoo/spec/domain/account-web.md)
for renewal and cookie policy; do not copy real credentials into commands/logs.

The four core assembled browser journeys (three account/team and one Computer)
and disposable PostgreSQL/process ownership are documented in
[`@chapchoo/e2e`](../../typescript/apps/e2e/README.md). Agent/Computer primary content is
server-rendered, then observed through visible-view bounded unary reads; see
[Computer web contracts](../chapchoo/spec/domain/computer-web.md).
Sentry upload configuration and Azents product pages were not copied.
