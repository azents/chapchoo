import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./src",
  use: { baseURL: "http://127.0.0.1:1421" },
  projects: [
    {
      name: "standalone",
      testMatch: "App.spec.ts",
    },
    {
      name: "client",
      testMatch: "Client.spec.ts",
    },
  ],
  webServer: { command: "pnpm run preview", url: "http://127.0.0.1:1421" },
});
