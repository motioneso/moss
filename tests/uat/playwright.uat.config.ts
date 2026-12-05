import { defineConfig, devices } from "@playwright/test";

const baseURL = process.env.JARVIS_UAT_BASE_URL;
const captureOff = process.env.MOSS_UAT_CAPTURE_OFF === "1";
const browserName = process.env.MOSS_UAT_BROWSER ?? "chromium";
if (browserName !== "chromium" && browserName !== "firefox") {
  throw new Error(`Unsupported MOSS_UAT_BROWSER: ${browserName}`);
}
const browserDevice =
  browserName === "firefox"
    ? devices["Desktop Firefox"]
    : {
        ...devices["Desktop Chrome"],
        channel: (process.env.PW_CHANNEL ?? (process.env.CI ? undefined : "chrome")) || undefined
      };
if (!baseURL) {
  throw new Error(
    "JARVIS_UAT_BASE_URL is not set — tests/uat/playwright.uat.config.ts must be invoked via " +
      "tests/uat/run-uat.ts (pnpm test:uat), which provisions the ephemeral stack and sets it."
  );
}

export default defineConfig({
  testDir: "./specs",
  testMatch: /.*\.uat\.spec\.ts/,
  timeout: 60_000,
  expect: {
    timeout: 10_000
  },
  retries: 0,
  ...(process.env.MOSS_APP_ACTIONS_REQUIRE_REAL_PROOF === "1"
    ? { globalSetup: "./app-actions-real-setup.ts" }
    : {}),
  use: {
    baseURL,
    actionTimeout: 30_000,
    trace: captureOff ? "off" : "retain-on-failure",
    ...(captureOff ? { screenshot: "off" as const, video: "off" as const } : {}),
    serviceWorkers: "block"
  },
  projects: [
    {
      name: browserName,
      use: browserDevice
    }
  ]
});
