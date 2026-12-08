import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./src",
  testMatch: "**/*.component.spec.ts",
  workers: 1,
  retries: 0,
  forbidOnly: true,
  use: {
    baseURL: "http://127.0.0.1:6017",
    browserName: "chromium",
    viewport: { width: 1280, height: 900 },
    locale: "en-US",
    colorScheme: "light",
    trace: "off",
    video: "off",
    screenshot: "off",
  },
  webServer: {
    command:
      "python3 ../../../scripts/serve-storybook.py 6017 storybook-static",
    url: "http://127.0.0.1:6017",
    reuseExistingServer: false,
  },
});
