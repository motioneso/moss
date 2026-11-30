import { defineConfig, devices } from "@playwright/test";

// Local runs use installed Google Chrome. CI installs bundled Chromium, so it keeps the default.
// PW_CHANNEL overrides either way (empty string selects bundled Chromium).
const chromeChannel =
  (process.env.PW_CHANNEL ?? (process.env.CI ? undefined : "chrome")) || undefined;

export default defineConfig({
  testDir: "./tests/sw",
  timeout: 30_000,
  expect: {
    timeout: 10_000
  },
  use: {
    baseURL: "http://127.0.0.1:4174",
    trace: "retain-on-failure"
  },
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"], channel: chromeChannel }
    }
  ],
  webServer: {
    command:
      "pnpm --filter @moss/web build && pnpm --filter @moss/web exec vite preview --host 127.0.0.1 --port 4174",
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
    url: "http://127.0.0.1:4174"
  }
});
