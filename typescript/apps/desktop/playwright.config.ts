import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./src",
  projects: [
    {
      name: "standalone",
      testMatch: "App.spec.ts",
      use: { baseURL: "http://127.0.0.1:1421" },
    },
    {
      name: "client",
      testMatch: "Client.spec.ts",
      use: { baseURL: "http://127.0.0.1:1422" },
    },
  ],
  webServer: [
    { command: "pnpm run preview", url: "http://127.0.0.1:1421" },
    { command: "pnpm run dev --port 1422", url: "http://127.0.0.1:1422" },
  ],
});
