# Desktop (macOS)

`@chapchoo/desktop` builds the Standalone React app using the [shared UI](../../typescript/packages/ui).
The [Tauri host](../../rust/apps/desktop) uses the pinned Rust toolchain and its own
lockfile. On Apple Silicon macOS with the Xcode Command Line Tools, run from the
repository root:

```sh
pnpm install --frozen-lockfile
pnpm --filter @chapchoo/desktop run tauri dev
```

Tauri builds the shared workspace packages through Turbo before running Vite
for development or packaging. The development command starts the loopback Vite
server and opens the native window. The content extends beneath the native
window controls. Drag the top of the canvas to move the window. The packaged
app embeds its production frontend.

The macOS packaging command uses the [local build cache](../../DEVELOPMENT.md#local-build-reuse).
The release profile sets optimization level 1 and 64 code generation units
for the desktop host and its RPC adapter. Third-party dependencies retain
Cargo's release defaults.

Open **New Agent** to select or connect Codex and save an Agent on this Mac.
The app prepares an Agent workspace and downloads the managed Codex release
on the first execution. **Settings** can switch future executions to a
compatible local Codex CLI.

The Mac workspace root defaults to `~/.chapchoo`. Change it in Settings by
choosing an empty owned directory on APFS. Reconnect every hosting account
and let outstanding work finish first. Confirm the destination and size.
The old tree remains on disk. To restore the default, use Settings again
so the latest contents are copied back. Never merge the two trees manually.

Epoch 2 requires matching desktop and server builds. Database preparation
refuses existing pre-epoch standalone or hosted Mac placements. Use a fresh
isolated development installation for testing. Do not overwrite an existing
installation, data directory or workspace.

```sh
pnpm exec turbo run format:check lint typecheck --filter=@chapchoo/desktop
pnpm --filter @chapchoo/desktop exec playwright install chromium
bash scripts/package-desktop-macos.sh /tmp/chapchoo-desktop
pnpm --filter @chapchoo/desktop test
bash scripts/check-standalone-macos.sh --managed
```

The native check exercises two Agents and a real Codex binary against a
disposable Responses fixture. Use `--local` with a compatible Codex on
`PATH` to test the installed source. The production preview exercises the
WebView presentation with a fixture for the Tauri command boundary.

For Client discovery development, run General Web and the backend separately.
Set `CHAPCHOO_DESKTOP_CLIENT_API_URL=http://127.0.0.1:50051` on General Web
using its existing loopback public URL. Launch the desktop development process
with `CHAPCHOO_DESKTOP_ALLOW_LOOPBACK_HTTP=1`. The two addresses must remain
loopback for the native validation command to admit plaintext. A deployed
installation advertises its HTTPS Client API origin.
For a local server that exposes Control, also set
`CHAPCHOO_DESKTOP_CONTROL_API_URL=http://127.0.0.1:50051` when Client and
Control share that listener. Use the actual component listener origin when
they run separately. The app checks Control before showing **This Mac** in a
connected account's **New Agent** wizard. Explicit account disconnect and app
Quit stop that account's or app's Connectors. Closing the window preserves
the app-owned execution.

Use **Add server** in the rail or **Server connections** in Settings to connect
a server account. The browser checks exercise both local and connected journeys
using the same production frontend embedded by Tauri.

The packaging command writes `chapchoo-macos-arm64.zip` and its SHA-256 file.
Extract the ZIP and open `Chapchoo.app` locally. The bundle declares macOS 14
or newer. The [on-demand workflow](../../.github/workflows/build-desktop.yaml) validates and
uploads the Apple Silicon archive on macOS 26. CI uses ad hoc signing. Public
distribution will require Developer ID signing and notarization.

The bundle identifier is `com.chapchoo.desktop`. The app uses it for its
macOS app data and cache directories and uses the same namespace for its
Keychain services. Builds from the previous namespace leave their files and
Keychain items in place. A fresh launch under the new identifier starts a
separate Standalone installation. Existing local Agents, connected account
sessions and Mac execution-host registrations require a coordinated migration
before replacing a machine's previous app.

The desktop icons are Tauri exports from the shared
[default identity](../../typescript/packages/ui/assets/icons/01-retriever/icon-1024.png).
When updating the source, run `tauri icon` through the desktop package with the
source PNG and a temporary output directory, then copy `icon.icns` and
`32x32.png` into the host's icon directory as `icon.icns` and `icon.png`.

A repository collaborator with write access can comment `/package-macos` on an
open PR. The workflow builds the exact PR head selected when it checks the
requester's permission. Find the ZIP and checksum in that workflow run. To
package a branch directly, select the branch and use **Run workflow** in
**Build macOS desktop artifact**. The [Apple pre-push hook](repository-tooling.md) selects
local macOS checks for the native host, linked Rust code, protocol, relay
probe and test inputs. PR workflows use Linux for desktop browser coverage.
The desktop frontend smoke test follows the desktop app, its shared packages
and build configuration. On main, macOS validation follows the simulator
tests on the same runner and reuses one Cargo cache for lint and tests.
