import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, devices } from "@playwright/test";

const currentDir = path.dirname(fileURLToPath(import.meta.url));
const localChrome = path.join(
  process.env.LOCALAPPDATA ?? "",
  "ms-playwright",
  "chromium-1255",
  "chrome-win64",
  "chrome.exe",
);

const backendDir = path.resolve(currentDir, "..", "backend-rust");
const binName = process.platform === "win32" ? "sentinel-taskmgr.exe" : "sentinel-taskmgr";
const exePath = process.env.SENTINEL_E2E_BIN ?? path.join(backendDir, "target", "debug", binName);
const dataDir = path.join(backendDir, "data-e2e");
const staticDir = path.join(backendDir, "static-web");

export default defineConfig({
  testDir: "./e2e",
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 60_000,
  expect: {
    timeout: 12_000,
  },
  reporter: [["list"]],
  use: {
    baseURL: "http://127.0.0.1:19475",
    headless: true,
    screenshot: "only-on-failure",
    trace: "retain-on-failure",
    launchOptions: fs.existsSync(localChrome) ? { executablePath: localChrome } : undefined,
  },
  projects: [
    {
      name: "chromium",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1440, height: 900 },
      },
    },
  ],
  webServer: {
    command: `"${exePath}" --bind 127.0.0.1:19475 --data-dir "${dataDir}" --static-dir "${staticDir}"`,
    url: "http://127.0.0.1:19475/api/v1/health/readiness",
    reuseExistingServer: false,
    timeout: 30_000,
  },
});
