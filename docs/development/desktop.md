# Desktop (macOS)

`@chapchoo/desktop` builds the React greeting using the [shared UI](../../typescript/packages/ui).
The [Tauri host](../../rust/apps/desktop) uses the pinned Rust toolchain and its own
lockfile. On Apple Silicon macOS with the Xcode Command Line Tools, run from the
repository root:

```sh
pnpm install --frozen-lockfile
pnpm --filter @chapchoo/desktop run tauri dev
```

The development command starts the loopback Vite server and opens the native
window. The content extends beneath the native window controls. Drag the
top of the canvas to move the window. The packaged app embeds its
production frontend.

```sh
pnpm exec turbo run format:check lint typecheck --filter=@chapchoo/desktop
pnpm --filter @chapchoo/desktop exec playwright install chromium
bash scripts/package-desktop-macos.sh /tmp/chapchoo-desktop
pnpm --filter @chapchoo/desktop test
```

The packaging command writes `chapchoo-macos-arm64.zip` and its SHA-256 file.
Extract the ZIP and open `Chapchoo.app` locally. The bundle declares macOS 14
or newer and the [CI job](../../.github/workflows/build-desktop.yaml) validates and
uploads the Apple Silicon archive on macOS 26. CI uses ad hoc signing. Public
distribution will require Developer ID signing and notarization.

The desktop icons are Tauri exports from the shared
[default identity](../../typescript/packages/ui/assets/icons/01-retriever/icon-1024.png).
When updating the source, run `tauri icon` through the desktop package with the
source PNG and a temporary output directory, then copy `icon.icns` and
`32x32.png` into the host's icon directory as `icon.icns` and `icon.png`.
