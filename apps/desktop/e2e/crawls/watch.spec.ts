import { createServer } from "node:http";
import { test, expect } from "@playwright/test";
import { startBridge } from "../support/bridge";
import type {} from "./bridge-harness";

// spec: OUT-287
// Ein zweiter Prozess auf demselben Datenordner ändert die Crawl-Verwaltung über denselben Kern wie die Kommandozeile.
test("changes of another process appear in the open management within 2 s", { tag: "@zeitbudget" }, async ({ page, context }) => {
  test.setTimeout(60_000);
  const server = createServer((request, response) => {
    response.setHeader("Content-Type", request.url === "/robots.txt" ? "text/plain" : "text/html");
    response.end(request.url === "/robots.txt" ? "User-agent: *\nAllow: /\n" : "<!doctype html><title>Shared folder</title><h1>Fixture</h1>");
  });
  await new Promise<void>(resolve => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("Fixture server has no TCP port");
  const app = await startBridge();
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
    // Der zweite Prozess crawlt selbst. Er hält seinen Crawl danach geöffnet, ändern und löschen soll er daher eine Kopie.
    await second.evaluate((url) => window.crawlsBridge.invoke("crawl.start", { source: { kind: "spider", url }, scope: "domain" }), `http://127.0.0.1:${address.port}/`);
    await expect.poll(() => second.evaluate(() => window.crawlsBridge.phase()), { timeout: 20_000 }).toBe("completed");
    const crawlIds = () => second.evaluate(async () => ((await window.crawlsBridge.invoke("crawls.list", { show: "all" })) as { crawl: { crawlId: string } }[]).map((r) => r.crawl.crawlId));
    const [original] = await crawlIds();
    await second.evaluate((crawlId) => window.crawlsBridge.invoke("crawls.duplicate", { ids: [crawlId] }), original!);
    await expect.poll(async () => (await crawlIds()).length).toBe(2);
    const id = (await crawlIds()).find((other) => other !== original)!;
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
    await new Promise<void>(resolve => server.close(() => resolve()));
  }
});
