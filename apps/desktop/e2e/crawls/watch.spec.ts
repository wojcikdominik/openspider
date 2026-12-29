import { test, expect } from "@playwright/test";
import { startBridge } from "../support/bridge";
import type {} from "./bridge-harness";

// spec: OUT-287
// Ein zweiter Prozess auf demselben Datenordner ändert die Crawl-Verwaltung über denselben Kern wie die Kommandozeile.
test("changes of another process appear in the open management within 2 s", { tag: "@zeitbudget" }, async ({ page, context }) => {
  test.setTimeout(60_000);
  const app = await startBridge({ fixture: "fx-ui-basic" });
  expect(app, "Real os-app bridge required").not.toBeNull();
  const other = await startBridge({ home: app!.home! });
  expect(other, "Second process required").not.toBeNull();
  try {
    await page.goto(`/e2e/crawls/bridge.html?bridge=${encodeURIComponent(app!.url)}`);
    await page.waitForFunction(() => !!window.crawlsBridge);
    await page.getByRole("button", { name: "Manage", exact: true }).click();
    await expect(page.getByRole("button", { name: "Refresh", exact: true })).toBeEnabled();
    const second = await context.newPage();
    await second.goto(`/e2e/crawls/bridge.html?bridge=${encodeURIComponent(other!.url)}`);
    await second.waitForFunction(() => !!window.crawlsBridge);
    const id = await second.evaluate(async () => ((await window.crawlsBridge.invoke("crawls.list", { show: "all" })) as { crawl: { crawlId: string } }[])[0]!.crawl.crawlId);
    await page.bringToFront();

    await second.evaluate((crawlId) => window.crawlsBridge.invoke("crawls.rename", { crawlId, name: "Changed outside" }), id);
    await expect(page.getByRole("cell", { name: "Changed outside", exact: true })).toBeVisible({ timeout: 2000 });
    await second.evaluate(() => window.crawlsBridge.invoke("projects.create", { name: "Outside project" }));
    await expect(page.getByRole("treegrid", { name: "Projects" })).toContainText("Outside project", { timeout: 2000 });
    await second.evaluate((crawlId) => window.crawlsBridge.invoke("crawls.delete", { ids: [crawlId] }), id);
    await expect(page.getByRole("cell", { name: "Changed outside", exact: true })).toHaveCount(0, { timeout: 2000 });
  } finally {
    await other?.stop();
    await app?.stop();
  }
});
