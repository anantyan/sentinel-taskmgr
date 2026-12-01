import fs from "node:fs";
import path from "node:path";
import { type Page, expect, test } from "@playwright/test";

const SCREENSHOT_DIR = path.resolve(process.cwd(), "test-results", "clinical-screenshots");
fs.mkdirSync(SCREENSHOT_DIR, { recursive: true });

const ADMIN_USER = "arya";
const ADMIN_PASS = "Sentinel#2026!";
const ADMIN_PIN = "2580";

async function ensureSignedIn(page: Page): Promise<void> {
  await page.goto("/");
  await page.waitForURL(/\/(auth|processes)/);

  if (page.url().includes("/processes")) {
    return;
  }

  const setupHeading = page.getByText(/First-Run Setup Wizard/i);
  const loginButton = page.getByRole("button", { name: /Masuk ke Task Manager/i });

  await Promise.race([
    setupHeading.waitFor({ state: "visible", timeout: 8000 }).catch(() => null),
    loginButton.waitFor({ state: "visible", timeout: 8000 }).catch(() => null),
  ]);

  if (await setupHeading.isVisible()) {
    await page.getByLabel("Username Admin").fill(ADMIN_USER);
    await page.getByLabel("Password", { exact: true }).fill(ADMIN_PASS);
    await page.getByLabel("Konfirmasi Password").fill(ADMIN_PASS);
    await page.getByLabel(/Action PIN Safety Lock/i).fill(ADMIN_PIN);
    await page.getByRole("button", { name: /Buat Admin & Masuk/i }).click();
  } else {
    await page.getByLabel("Username", { exact: true }).fill(ADMIN_USER);
    await page.getByLabel("Password", { exact: true }).fill(ADMIN_PASS);
    await loginButton.click();
  }

  await page.waitForURL("**/processes");
}

async function assertNoHorizontalOverflow(page: Page, label: string): Promise<void> {
  const dims = await page.evaluate(() => ({
    scrollWidth: document.documentElement.scrollWidth,
    clientWidth: document.documentElement.clientWidth,
  }));
  expect(
    dims.scrollWidth,
    `${label}: horizontal overflow ${dims.scrollWidth} > ${dims.clientWidth}`,
  ).toBeLessThanOrEqual(dims.clientWidth + 1);
}

test.describe("Multi-OS Adaptive UI & Capabilities Clinical E2E", () => {
  test("Layer 3.1: Live Host exposes HostCapabilities & renders OS variant + Elevation badge", async ({
    page,
  }) => {
    const overviewPromise = page.waitForResponse(
      (resp) => resp.url().includes("/api/v1/system/overview") && resp.status() === 200,
    );

    await ensureSignedIn(page);
    const overviewResp = await overviewPromise;
    const overviewJson = await overviewResp.json();

    expect(overviewJson.capabilities).toBeTruthy();
    expect(["windows", "linux", "macos"]).toContain(overviewJson.capabilities.os_family);
    expect(overviewJson.capabilities.os_variant.length).toBeGreaterThan(0);
    expect(["scm", "systemd", "launchd", "none"]).toContain(
      overviewJson.capabilities.service_manager,
    );
    expect(overviewJson.capabilities.throttle_label.length).toBeGreaterThan(0);

    await expect(page.getByTestId("os-variant-badge")).toHaveText(
      overviewJson.capabilities.os_variant,
    );
    await expect(page.getByTestId("elevation-badge")).toBeVisible();
    await assertNoHorizontalOverflow(page, "Live Host Desktop 1440x900");
  });

  test("Layer 3.2: Simulated Linux systemd Remote Node adapts controls, signals, labels & responsive layout", async ({
    page,
  }) => {
    await page.route("**/api/v1/system/overview*", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          hostname: "prod-ubuntu-01",
          os_name: "Ubuntu",
          os_version: "24.04",
          kernel_version: "6.8.0-45-generic",
          cpu_brand: "AMD EPYC 7543P",
          physical_cores: 8,
          logical_processors: 16,
          total_memory_bytes: 32 * 1024 ** 3,
          used_memory_bytes: 12 * 1024 ** 3,
          uptime_seconds: 86400,
          is_elevated: true,
          agent_pid: 1001,
          ip_addresses: ["100.64.0.88"],
          process_count: 145,
          capabilities: {
            os_family: "linux",
            os_variant: "Ubuntu 24.04",
            service_manager: "systemd",
            startup_manager: "xdg_systemd",
            throttle_label: "Nice + Ionice",
            supports_priority: true,
            supports_affinity: true,
            supports_efficiency: true,
            supports_suspend: true,
            supports_graceful_stop: true,
            supports_trim_ram: true,
            supports_services: true,
            supports_startup: true,
            supports_gpu_metrics: false,
          },
        }),
      });
    });

    await page.route("**/api/v1/details/processes*", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify([
          {
            pid: 2222,
            parent_pid: 1,
            name: "nginx",
            status: "running",
            user: "www-data",
            cpu_pct: 6.4,
            memory_bytes: 128 * 1024 * 1024,
            priority: "normal",
            affinity_mask: 0xffff,
            system_affinity_mask: 0xffff,
            efficiency_mode: false,
            suspended: false,
            exe_path: "/usr/sbin/nginx",
            is_protected: false,
          },
        ]),
      });
    });

    await page.route("**/api/v1/services*", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify([
          {
            name: "nginx.service",
            display_name: "nginx",
            description: "A high performance web server",
            status: "running",
            start_type: "auto",
            pid: 2222,
            is_protected: false,
          },
        ]),
      });
    });

    await ensureSignedIn(page);

    await expect(page.getByTestId("os-variant-badge")).toHaveText("Ubuntu 24.04");
    await expect(page.getByTestId("elevation-badge")).toHaveText("Root");

    // Processes tab -> Unix signals
    await expect(page.getByRole("button", { name: /Stop \(SIGTERM\)/i })).toBeVisible();
    await expect(page.getByRole("button", { name: /Force Kill \(SIGKILL\)/i })).toBeVisible();
    await assertNoHorizontalOverflow(page, "Linux Processes Desktop");

    // Details tab -> Nice + Ionice
    await page.getByRole("link", { name: /^Details$/i }).click();
    await page.waitForURL("**/details");
    await expect(page.getByRole("button", { name: /Nice \+ Ionice/i })).toBeVisible();
    await assertNoHorizontalOverflow(page, "Linux Details Desktop");
    await page.screenshot({
      path: path.join(SCREENSHOT_DIR, "13-linux-mode-desktop.png"),
      fullPage: false,
    });

    // Services tab -> systemd
    await page.getByRole("link", { name: /^Services$/i }).click();
    await page.waitForURL("**/services");
    await expect(page.getByText(/Linux systemd Unit Manager/i)).toBeVisible();
    await assertNoHorizontalOverflow(page, "Linux Services Desktop");

    // Performance tab -> Drop Page Cache (root) + mobile overflow check
    await page.getByRole("link", { name: /^Performance$/i }).click();
    await page.waitForURL("**/performance");
    await page.getByRole("button", { name: /Memory/i }).click();
    await expect(page.getByRole("button", { name: /Drop Page Cache \(root\)/i })).toBeVisible();

    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(150);
    await assertNoHorizontalOverflow(page, "Linux Performance Mobile 390x844");
  });

  test("Layer 3.3: Simulated macOS launchd Node disables CPU Affinity with badge & adapts labels", async ({
    page,
  }) => {
    await page.route("**/api/v1/system/overview*", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          hostname: "mac-studio-m2",
          os_name: "macOS",
          os_version: "15.2 Sequoia",
          kernel_version: "24.2.0",
          cpu_brand: "Apple M2 Max",
          physical_cores: 12,
          logical_processors: 12,
          total_memory_bytes: 64 * 1024 ** 3,
          used_memory_bytes: 22 * 1024 ** 3,
          uptime_seconds: 172800,
          is_elevated: false,
          agent_pid: 2002,
          ip_addresses: ["100.64.0.99"],
          process_count: 210,
          capabilities: {
            os_family: "macos",
            os_variant: "macOS 15.2 Sequoia",
            service_manager: "launchd",
            startup_manager: "launchagents",
            throttle_label: "E-Core (taskpolicy)",
            supports_priority: true,
            supports_affinity: false,
            supports_efficiency: true,
            supports_suspend: true,
            supports_graceful_stop: true,
            supports_trim_ram: false,
            supports_services: true,
            supports_startup: true,
            supports_gpu_metrics: false,
          },
        }),
      });
    });

    await page.route("**/api/v1/details/processes*", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify([
          {
            pid: 3333,
            parent_pid: 1,
            name: "node",
            status: "running",
            user: "studio",
            cpu_pct: 9.2,
            memory_bytes: 256 * 1024 * 1024,
            priority: "normal",
            affinity_mask: 0xfff,
            system_affinity_mask: 0xfff,
            efficiency_mode: false,
            suspended: false,
            exe_path: "/opt/homebrew/bin/node",
            is_protected: false,
          },
        ]),
      });
    });

    await page.route("**/api/v1/services*", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify([
          {
            name: "com.apple.WindowServer",
            display_name: "WindowServer",
            description: "macOS launchd job (com.apple.WindowServer)",
            status: "running",
            start_type: "auto",
            pid: 180,
            is_protected: true,
          },
        ]),
      });
    });

    await ensureSignedIn(page);

    await expect(page.getByTestId("os-variant-badge")).toHaveText("macOS 15.2 Sequoia");

    await page.getByRole("link", { name: /^Details$/i }).click();
    await page.waitForURL("**/details");
    await page.getByText("node").click();

    await expect(page.getByTestId("affinity-unsupported-badge")).toHaveText(
      /Affinity tidak didukung di macOS/i,
    );
    await expect(page.getByRole("button", { name: /Set affinity/i })).toBeDisabled();
    await expect(page.getByRole("button", { name: /E-Core \(taskpolicy\)/i })).toBeVisible();
    await assertNoHorizontalOverflow(page, "macOS Details Desktop");
    await page.screenshot({
      path: path.join(SCREENSHOT_DIR, "14-macos-mode-desktop.png"),
      fullPage: false,
    });

    await page.getByRole("link", { name: /^Services$/i }).click();
    await page.waitForURL("**/services");
    await expect(page.getByText(/macOS launchd Daemon\/Agent Control/i)).toBeVisible();
    await assertNoHorizontalOverflow(page, "macOS Services Desktop");

    await page.getByRole("link", { name: /^Performance$/i }).click();
    await page.waitForURL("**/performance");
    await page.getByRole("button", { name: /Memory/i }).click();
    await expect(page.getByRole("button", { name: /Purge Memory \(root\)/i })).toBeDisabled();
    await assertNoHorizontalOverflow(page, "macOS Performance Desktop");
  });
});
