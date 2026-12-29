import { test, expect } from "@playwright/test";
import { startFakeBridge, type FakeBridge } from "../support/fake-bridge";
import fixture from "./sidebar-dto.json" with { type: "json" };
import tickFixture from "../../src/ipc/__fixtures__/Tick.json" with { type: "json" };
import type { IssueCatalogEntry } from "../../src/ipc/gen/IssueCatalogEntry";
import type { IssuesArgs } from "../../src/ipc/gen/IssuesArgs";
import type { Tick } from "../../src/ipc/gen/Tick";

// Issues tab with adjusted issues (UI-151) over real WebSocket IPC against the fake bridge.
const tick = { ...tickFixture, notices: [] };
const DUPLICATE: IssueCatalogEntry = { id: "page-titles-duplicate", tab: "Page Titles", filter: "Duplicate", labelTemplate: "Duplicate", type: "opportunity", priority: "medium", enabled: true };
interface Dto { schemaVersion: number; generator: string; config: { issues?: { overrides?: { id: string; enabled?: boolean }[] } } }

let bridge: FakeBridge;
let config: Dto;
test.beforeEach(async ({ page }) => {
  config = { schemaVersion: 2, generator: "openspider test", config: {} };
  bridge = await startFakeBridge();
  bridge.core.settings.general.language = "en";
  bridge.core.handlers.set("sidebar.overview", () => fixture.overview);
  bridge.core.handlers.set("sidebar.issueExplain", () => fixture.explanation);
  bridge.core.handlers.set("analysis.status", () => fixture.analysis);
  bridge.core.handlers.set("config.get", () => config);
  bridge.core.handlers.set("config.set", (args) => { config = args as Dto; return { invalidatedSteps: [], deferred: [] }; });
  bridge.core.handlers.set("config.issueCatalog", () => [DUPLICATE]);
  bridge.core.handlers.set("sidebar.issues", (args) => {
    const off = config.config.issues?.overrides?.some((o) => o.id === DUPLICATE.id && o.enabled === false) ?? false;
    const show = (args as IssuesArgs).show ?? "found";
    return fixture.issues
      .map((r) => (r.id === "Page Titles/Duplicate" && off ? { ...r, disabled: true } : { ...r, disabled: false }))
      .filter((r) => show === "all" || r.disabled === (show === "disabled"));
  });
  await page.goto(`/?bridge=${encodeURIComponent(bridge.url)}`);
  await expect(page.locator('[data-sidebar-ready="true"]')).toBeVisible();
  bridge.core.emit("main", { kind: "tick", tick: tick as Tick });
  await page.getByRole("tab", { name: "Issues", exact: true }).click();
});
test.afterEach(async () => { await bridge.stop(); });

// spec: UI-151
test("turning an issue off moves it to the list of issues turned off, with the same count", async ({ page }) => {
  const sidebar = page.getByRole("complementary", { name: "Sidebar" });
  const row = sidebar.getByRole("row", { name: /Page Titles: Duplicate/ });
  await sidebar.getByRole("button", { name: "Page Titles: Duplicate", exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Turn off issue" }).click();
  await expect(row).toHaveCount(0);
  expect(config.config.issues?.overrides).toEqual([{ id: DUPLICATE.id, enabled: false }]);
  await sidebar.getByLabel("Show", { exact: true }).selectOption("disabled");
  await expect(row).toContainText("off");
  await expect(row).toContainText("8.0 %");
  // The filter of the issue stays usable.
  await sidebar.getByRole("button", { name: "Page Titles: Duplicate", exact: true }).click();
  await expect(sidebar.getByRole("region", { name: "Issue explanation" })).toBeVisible();
});
