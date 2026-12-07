import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./src",
  use: { baseURL: "http://127.0.0.1:1421" },
  webServer: {
    command: "pnpm run preview",
    url: "http://127.0.0.1:1421",
  },
});
