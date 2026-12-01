import fs from "node:fs";
import path from "node:path";
import { type Page, expect, test } from "@playwright/test";

const SCREENSHOT_DIR = path.resolve(process.cwd(), "test-results", "clinical-screenshots");

fs.mkdirSync(SCREENSHOT_DIR, { recursive: true });

const ADMIN_USER = "arya";
const ADMIN_PASS = "Sentinel#2026!";
const ADMIN_PIN = "2580";

interface ClinicalWatcher {
  consoleErrors: string[];
  pageErrors: string[];
  serverErrors: string[];
}

function attachClinicalWatchers(page: Page): ClinicalWatcher {
  const watcher: ClinicalWatcher = {
    consoleErrors: [],
    pageErrors: [],
    serverErrors: [],
  };
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      watcher.consoleErrors.push(msg.text());
    }
  });
  page.on("pageerror", (err) => {
    watcher.pageErrors.push(err.message);
  });
  page.on("response", (resp) => {
    if (resp.status() >= 500) {
      watcher.serverErrors.push(`${resp.status()} ${resp.url()}`);
    }
  });
  return watcher;
}

function assertCleanWatcher(watcher: ClinicalWatcher): void {
  expect(watcher.consoleErrors, `Console errors: ${watcher.consoleErrors.join(" | ")}`).toEqual([]);
  expect(watcher.pageErrors, `Page errors: ${watcher.pageErrors.join(" | ")}`).toEqual([]);
  expect(watcher.serverErrors, `HTTP >= 500 errors: ${watcher.serverErrors.join(" | ")}`).toEqual(
    [],
  );
}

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

async function unlockSafetyPin(page: Page, pin: string): Promise<void> {
  const headerButton = page.getByRole("button", { name: /Safety Lock/i });
  await headerButton.click();

  const dialog = page.locator("dialog[open]").first();
  await expect(dialog).toBeVisible();

  // Verify symmetric dialog centering inside viewport
  const box = await dialog.boundingBox();
  const vp = page.viewportSize();
  expect(box).not.toBeNull();
  expect(vp).not.toBeNull();
  if (box && vp) {
    const leftGap = box.x;
    const rightGap = vp.width - (box.x + box.width);
    expect(Math.abs(leftGap - rightGap)).toBeLessThanOrEqual(4);
  }

  const lockNowBtn = page.getByRole("button", { name: /Kunci Sekarang/i });
  if (await lockNowBtn.isVisible()) {
    await page.getByRole("button", { name: "Tutup", exact: true }).click();
    return;
  }

  await page.getByLabel(/Action PIN \(4–6 digit\)/i).fill(pin);
  await page.getByRole("button", { name: /Buka Kunci 5 Menit/i }).click();
  await expect(dialog).toBeHidden();
}

test.describe
  .serial("Sentinel Task Manager — Clinical Production Verification", () => {
    test("1. First-run setup, zero-token WebStorage invariant & silent HttpOnly refresh", async ({
      page,
    }) => {
      const watcher = attachClinicalWatchers(page);

      await page.goto("/");
      await page.waitForURL("**/auth");
      await expect(page.getByText(/First-Run Setup Wizard/i)).toBeVisible();

      await page.screenshot({
        path: path.join(SCREENSHOT_DIR, "01-auth-desktop.png"),
        fullPage: false,
      });

      await page.getByLabel("Username Admin").fill(ADMIN_USER);
      await page.getByLabel("Password", { exact: true }).fill(ADMIN_PASS);
      await page.getByLabel("Konfirmasi Password").fill(ADMIN_PASS);
      await page.getByLabel(/Action PIN Safety Lock/i).fill(ADMIN_PIN);
      await page.getByRole("button", { name: /Buat Admin & Masuk/i }).click();

      await page.waitForURL("**/processes");
      await expect(page.locator('[data-testid="virtual-process-row"]').first()).toBeVisible();

      // Verify ZERO tokens in localStorage or sessionStorage
      const storageDump = await page.evaluate(() => {
        const ls = Object.fromEntries(Object.entries(localStorage));
        const ss = Object.fromEntries(Object.entries(sessionStorage));
        return JSON.stringify({ ls, ss });
      });
      expect(storageDump).not.toMatch(/eyJ[A-Za-z0-9_-]{8,}/);
      expect(storageDump).not.toContain("accessToken");
      expect(storageDump).not.toContain("refreshToken");
      expect(storageDump).not.toContain("actionToken");

      // Reload triggers silent HttpOnly refresh without redirecting back to /auth
      await page.reload();
      await page.waitForURL("**/processes");
      await expect(page.locator('[data-testid="virtual-process-row"]').first()).toBeVisible();

      assertCleanWatcher(watcher);
    });

    test("2. Live 1:1 Task Manager parity across all 8 tabs & Settings Multi-PC lifecycle", async ({
      page,
    }) => {
      const watcher = attachClinicalWatchers(page);
      await ensureSignedIn(page);

      // Processes tab: virtualization bound, Flat/Grouped toggle, Anti-BSOD System protection
      const virtualRows = page.locator('[data-testid="virtual-process-row"]');
      await expect(virtualRows.first()).toBeVisible();
      const rowCount = await virtualRows.count();
      expect(rowCount).toBeGreaterThan(0);
      expect(rowCount).toBeLessThanOrEqual(35);

      await page.screenshot({
        path: path.join(SCREENSHOT_DIR, "02-processes-desktop.png"),
        fullPage: false,
      });

      await page.getByRole("button", { name: "Flat", exact: true }).click();
      const searchInput = page.getByLabel("Search processes, services, or details");
      await searchInput.fill("System");
      const systemRow = virtualRows.filter({ hasText: /^System/ }).first();
      await expect(systemRow).toBeVisible();
      await systemRow.click();
      await expect(page.getByRole("button", { name: /End task/i })).toBeDisabled();
      await searchInput.fill("");
      await page.getByRole("button", { name: "Grouped", exact: true }).click();

      // Performance tab: 12 logical cores + canvas + resource tab switches
      await page.getByRole("link", { name: "Performance" }).click();
      await page.waitForURL("**/performance");
      const coreCards = page.locator('[data-testid="logical-core-card"]');
      await expect(coreCards).toHaveCount(12);
      const canvasDims = await page.locator("canvas").first().boundingBox();
      expect(canvasDims).not.toBeNull();
      expect((canvasDims?.width ?? 0) > 10 && (canvasDims?.height ?? 0) > 10).toBe(true);

      await page.screenshot({
        path: path.join(SCREENSHOT_DIR, "03-performance-desktop.png"),
        fullPage: false,
      });

      await page.getByRole("button", { name: /Overall utilization/i }).click();
      await page
        .getByRole("button", { name: /Memory/i })
        .first()
        .click();
      await expect(page.getByRole("button", { name: /Trim Working Sets/i })).toBeVisible();
      await page.getByRole("button", { name: /GPU 0/i }).click();

      // Unlock Safety Lock PIN dialog check + screenshot
      await page.getByRole("button", { name: /Safety Lock/i }).click();
      const pinDialog = page.locator("dialog[open]").first();
      await expect(pinDialog).toBeVisible();
      await page.screenshot({
        path: path.join(SCREENSHOT_DIR, "04-pin-modal-desktop.png"),
        fullPage: false,
      });
      await page.getByLabel(/Action PIN \(4–6 digit\)/i).fill(ADMIN_PIN);
      await page.getByRole("button", { name: /Buka Kunci 5 Menit/i }).click();
      await expect(pinDialog).toBeHidden();

      // Details tab: Affinity bitmask modal with 12 CPUs
      await page.getByRole("link", { name: "Details" }).click();
      await page.waitForURL("**/details");
      const detailRows = page.locator('[data-testid="virtual-detail-row"]');
      await expect(detailRows.first()).toBeVisible();
      expect(await detailRows.count()).toBeLessThanOrEqual(35);

      await searchInput.fill("explorer.exe");
      if ((await detailRows.count()) > 0) {
        await detailRows.first().click();
        await page.getByRole("button", { name: /Set affinity/i }).click();
        await expect(page.locator("dialog[open]")).toBeVisible();
        await expect(page.getByText(/<All Processors>/i)).toBeVisible();
        await page.getByRole("button", { name: "Batal" }).click();
      }
      await searchInput.fill("");

      // Startup apps & Users
      await page.getByRole("link", { name: "Startup apps" }).click();
      await page.waitForURL("**/startup");
      await expect(page.getByRole("heading", { name: "Startup apps" })).toBeVisible();

      await page.getByRole("link", { name: "Users" }).click();
      await page.waitForURL("**/users");
      await expect(page.getByRole("heading", { name: "Users" })).toBeVisible();

      // Services tab: Anti-BSOD RpcSs protection
      await page.getByRole("link", { name: "Services" }).click();
      await page.waitForURL("**/services");
      const svcRows = page.locator('[data-testid="virtual-service-row"]');
      await expect(svcRows.first()).toBeVisible();
      await searchInput.fill("RpcSs");
      const rpcRow = svcRows.filter({ hasText: /^RpcSs/ }).first();
      await expect(rpcRow).toBeVisible();
      await rpcRow.click();
      await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeDisabled();
      await searchInput.fill("");

      // Kill Switch tab + Watchdog Rule CRUD + Custom Whitelist CRUD + Panic Modal
      await page.getByRole("link", { name: "Kill Switch" }).click();
      await page.waitForURL("**/kill-switch");
      await expect(page.getByRole("heading", { name: /Kill Switch/i })).toBeVisible();
      await page.screenshot({
        path: path.join(SCREENSHOT_DIR, "05-killswitch-desktop.png"),
        fullPage: false,
      });

      await page.getByLabel("Nama Rule").fill("E2E Sentinel Guard");
      await page.getByRole("button", { name: /Simpan Rule/i }).click();
      await expect(page.getByRole("heading", { name: "E2E Sentinel Guard" })).toBeVisible();
      await page.getByRole("button", { name: "Delete rule E2E Sentinel Guard" }).click();
      await expect(page.getByRole("heading", { name: "E2E Sentinel Guard" })).toBeHidden();

      await page.getByRole("button", { name: /Protected Whitelist/i }).click();
      await page.getByPlaceholder(/Nama proses \(cth: Code.exe\)/i).fill("notepad.exe");
      await page.getByRole("button", { name: "Tambah", exact: true }).click();
      await expect(page.getByText("notepad.exe", { exact: true })).toBeVisible();
      await page.getByRole("button", { name: "Remove notepad.exe" }).click();
      await expect(page.getByText("notepad.exe", { exact: true })).toBeHidden();

      // Open Header Panic Relief Modal
      await page.getByRole("button", { name: "Panic", exact: true }).click();
      const panicDialog = page.locator("dialog[open]").first();
      await expect(panicDialog).toBeVisible();
      await expect(panicDialog.getByText(/Emergency Relief \(Kill Switch\)/i)).toBeVisible();
      await page.screenshot({
        path: path.join(SCREENSHOT_DIR, "06-panic-modal-desktop.png"),
        fullPage: false,
      });
      await page.keyboard.press("Escape");
      await expect(panicDialog).toBeHidden();

      // Settings tab: Remote PC Profile CRUD, RustDesk URI, Light Mode, Change PIN
      await page.getByRole("link", { name: "Settings" }).click();
      await page.waitForURL("**/settings");
      await expect(page.locator('[data-testid="pc-profile-card-local"]')).toBeVisible();
      await expect(page.getByText("Online").first()).toBeVisible();
      await page.screenshot({
        path: path.join(SCREENSHOT_DIR, "07-settings-desktop.png"),
        fullPage: false,
      });

      await page.getByRole("button", { name: /Add Remote PC/i }).click();
      await page.getByLabel("Nama PC Target").fill("Workstation Lab");
      await page.getByLabel(/RustDesk ID/i).fill("987654321");
      await page.getByRole("button", { name: /Simpan Profile/i }).click();

      // Reverse token dialog appears automatically -> close
      await expect(page.getByText(/Reverse WebSocket Agent Enrollment/i)).toBeVisible();
      await page.getByRole("button", { name: "Selesai", exact: true }).click();

      await expect(page.getByRole("heading", { name: "Workstation Lab" })).toBeVisible();
      await expect(page.locator('a[href="rustdesk://987654321"]').first()).toBeVisible();

      const pcSelect = page.getByLabel("Active remote PC profile");
      await expect(pcSelect).toContainText("Workstation Lab");

      // Light Mode visual verification
      await page.getByRole("button", { name: /Mica Light/i }).click();
      await expect(page.locator("html")).toHaveClass(/light/);
      await page.screenshot({
        path: path.join(SCREENSHOT_DIR, "08-settings-light-desktop.png"),
        fullPage: false,
      });
      await page.getByRole("button", { name: /Mica Dark/i }).click();

      // Change Action PIN roundtrip 2580 -> 4321 -> verify unlock -> restore 2580
      await page.getByLabel("PIN Saat Ini").fill(ADMIN_PIN);
      await page.getByLabel(/PIN Baru/i).fill("4321");
      await page.getByLabel("Konfirmasi PIN").fill("4321");
      await page.getByRole("button", { name: /Perbarui Action PIN/i }).click();
      await expect(page.getByText(/Action PIN berhasil diubah/i)).toBeVisible();

      await unlockSafetyPin(page, "4321");

      await page.getByLabel("PIN Saat Ini").fill("4321");
      await page.getByLabel(/PIN Baru/i).fill(ADMIN_PIN);
      await page.getByLabel("Konfirmasi PIN").fill(ADMIN_PIN);
      await page.getByRole("button", { name: /Perbarui Action PIN/i }).click();
      await expect(page.getByText(/Action PIN berhasil diubah/i)).toBeVisible();

      // Unlock again and delete test profile cleanly
      await unlockSafetyPin(page, ADMIN_PIN);
      await page.getByRole("button", { name: "Delete Workstation Lab" }).click();
      await expect(page.getByRole("heading", { name: "Workstation Lab" })).toBeHidden();

      assertCleanWatcher(watcher);
    });

    test("3. Clinical UI geometry, margin, padding & zero-overflow audit on Desktop (1440x900) and Android (390x844)", async ({
      page,
    }) => {
      const watcher = attachClinicalWatchers(page);
      await ensureSignedIn(page);

      const routes = [
        "/processes",
        "/performance",
        "/startup",
        "/users",
        "/details",
        "/services",
        "/kill-switch",
        "/settings",
      ] as const;

      // 1. Desktop 1440x900 Geometry Audit
      await page.setViewportSize({ width: 1440, height: 900 });
      for (const route of routes) {
        await page.goto(route);
        await page.waitForTimeout(250);

        const metrics = await page.evaluate(() => {
          const doc = document.documentElement;
          const header = document.querySelector("header")?.getBoundingClientRect();
          const mainEl = document.querySelector("main");
          const mainStyle = mainEl ? window.getComputedStyle(mainEl) : null;
          return {
            scrollWidth: doc.scrollWidth,
            innerWidth: window.innerWidth,
            headerRight: header?.right ?? 0,
            mainPadLeft: mainStyle ? Number.parseFloat(mainStyle.paddingLeft) : 0,
            mainPadRight: mainStyle ? Number.parseFloat(mainStyle.paddingRight) : 0,
          };
        });

        expect(metrics.scrollWidth, `Desktop overflow on ${route}`).toBeLessThanOrEqual(
          metrics.innerWidth,
        );
        expect(metrics.headerRight, `Header exceeds desktop width on ${route}`).toBeLessThanOrEqual(
          metrics.innerWidth + 1,
        );
        expect(metrics.mainPadLeft).toBeGreaterThanOrEqual(12);
        expect(Math.abs(metrics.mainPadLeft - metrics.mainPadRight)).toBeLessThanOrEqual(2);
      }

      // 2. Android Mobile 390x844 Geometry + Bottom Nav + Tap-Target Audit
      await page.setViewportSize({ width: 390, height: 844 });
      const mobileShots = new Map<string, string>([
        ["/processes", "09-processes-mobile.png"],
        ["/performance", "10-performance-mobile.png"],
        ["/kill-switch", "11-killswitch-mobile.png"],
        ["/settings", "12-settings-mobile.png"],
      ]);

      for (const route of routes) {
        await page.goto(route);
        await page.waitForTimeout(300);

        const m = await page.evaluate(() => {
          const doc = document.documentElement;
          const header = document.querySelector("header")?.getBoundingClientRect();
          const mainEl = document.querySelector("main");
          const mainStyle = mainEl ? window.getComputedStyle(mainEl) : null;
          const mobileNav = document.querySelector('nav[aria-label="Mobile quick navigation"]');
          const mobileNavRect = mobileNav?.getBoundingClientRect();
          const touchItems = mobileNav
            ? Array.from(mobileNav.querySelectorAll("a, button")).map(
                (el) => el.getBoundingClientRect().height,
              )
            : [];
          return {
            scrollWidth: doc.scrollWidth,
            innerWidth: window.innerWidth,
            headerRight: header?.right ?? 0,
            mainPadLeft: mainStyle ? Number.parseFloat(mainStyle.paddingLeft) : 0,
            mainPadRight: mainStyle ? Number.parseFloat(mainStyle.paddingRight) : 0,
            mainPadBottom: mainStyle ? Number.parseFloat(mainStyle.paddingBottom) : 0,
            mobileNavVisible: Boolean(mobileNavRect && mobileNavRect.height >= 44),
            minTouchHeight: touchItems.length > 0 ? Math.min(...touchItems) : 0,
          };
        });

        expect(m.scrollWidth, `Mobile 390px overflow on ${route}`).toBeLessThanOrEqual(
          m.innerWidth,
        );
        expect(m.headerRight, `Mobile header overflow on ${route}`).toBeLessThanOrEqual(
          m.innerWidth + 1,
        );
        expect(m.mainPadLeft).toBeGreaterThanOrEqual(12);
        expect(Math.abs(m.mainPadLeft - m.mainPadRight)).toBeLessThanOrEqual(2);
        expect(m.mainPadBottom).toBeGreaterThanOrEqual(64);
        expect(m.mobileNavVisible).toBe(true);
        expect(m.minTouchHeight).toBeGreaterThanOrEqual(44);

        const shotName = mobileShots.get(route);
        if (shotName) {
          await page.screenshot({
            path: path.join(SCREENSHOT_DIR, shotName),
            fullPage: false,
          });
        }
      }

      assertCleanWatcher(watcher);
    });

    test("4. Clinical CDP V8 JS Heap Memory Audit (< 45 MB ceiling, < 12 MB retention)", async ({
      context,
      page,
    }) => {
      const watcher = attachClinicalWatchers(page);
      await ensureSignedIn(page);

      const client = await context.newCDPSession(page);
      await client.send("Performance.enable");
      await client.send("HeapProfiler.enable");

      const measureHeapMb = async () => {
        await client.send("HeapProfiler.collectGarbage");
        await page.waitForTimeout(150);
        const { metrics } = await client.send("Performance.getMetrics");
        const used = metrics.find((m) => m.name === "JSHeapUsedSize")?.value ?? 0;
        return used / (1024 * 1024);
      };

      const baselineMb = await measureHeapMb();

      const navOrder = [
        "/performance",
        "/startup",
        "/users",
        "/details",
        "/services",
        "/kill-switch",
        "/settings",
        "/processes",
      ];

      for (let cycle = 0; cycle < 2; cycle++) {
        for (const pathUrl of navOrder) {
          await page.goto(pathUrl);
          await page.waitForTimeout(350);
        }
      }

      const postCycleMb = await measureHeapMb();
      const deltaMb = postCycleMb - baselineMb;

      console.info(
        `[CDP Heap Audit] baseline=${baselineMb.toFixed(2)} MB, postCycle=${postCycleMb.toFixed(2)} MB, delta=${deltaMb.toFixed(2)} MB`,
      );

      expect(postCycleMb).toBeLessThan(45);
      expect(deltaMb).toBeLessThan(12);

      assertCleanWatcher(watcher);
    });
  });
