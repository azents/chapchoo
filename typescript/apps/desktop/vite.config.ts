import { defineConfig } from "vite";

export default defineConfig({
  build: {
    rolldownOptions: {
      // This client-only bundle can discard the shared UI's React server directives.
      checks: { moduleLevelDirective: false },
    },
  },
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
  },
  preview: {
    host: "127.0.0.1",
    port: 1421,
    strictPort: true,
  },
  // Tauri owns the native development diagnostics.
  clearScreen: false,
});
