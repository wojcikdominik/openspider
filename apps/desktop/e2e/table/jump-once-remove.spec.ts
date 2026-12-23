// Sprung aus dem Visualisierungsfenster und „Entfernen“ gegen die echte Bridge: Geprüft wird im Kern, welche URLs wirklich
// weg sind. Vorher blieb die Sprung-URL gesetzt; Umsortieren ersetzte die Auswahl durch sie, und sie wurde entfernt.
import { createServer, type Server } from "node:http";
import { expect, test, type Page } from "@playwright/test";
import { startBridge, type Bridge } from "../support/bridge";

const COUNT = 12;
// Room for all twelve rows: they are clicked by position.
test.use({ viewport: { width: 1440, height: 1100 } });
const grid = (page: Page) => page.locator(".os-data-grid");
let bridge: Bridge | null = null; let server: Server; let base = ""; let viz: Page;

const names = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => `/p${String(from + i).padStart(2, "0")}`);
async function invoke<T>(page: Page, cmd: string, args: unknown): Promise<T> {
  return page.evaluate(async ({ cmd, args }) => {
    const path = "/src/ipc/client.ts";
    const { client } = await import(/* @vite-ignore */ path);
    return client.invoke(cmd, args);
  }, { cmd, args }) as Promise<T>;
}
/** Path → URL id of everything the core holds in Internal/All. */
async function inCore(page: Page): Promise<Map<string, number>> {
  const handle = await invoke<{ viewId: string; version: number; total: number }>(page, "view.open", { spec: { kind: "tab", tab: "Internal", filter: "All", sort: [] }, columns: ["Address"] });
  try {
    const rows = await invoke<{ rowKeys: number[]; cells: unknown[][] }>(page, "view.rows", { viewId: handle.viewId, version: handle.version, offset: 0, limit: 100, columns: ["Address"] });
    return new Map(rows.rowKeys.map((id, i) => [new URL(String(rows.cells[i]![0])).pathname, id]));
  } finally { await invoke(page, "view.close", { viewId: handle.viewId }); }
}
async function table(page: Page): Promise<{ ids: number[] | "all"; viewId: string | null; opsDone: number }> {
  return page.evaluate(async () => {
    const paths = ["/src/features/table/selection.ts", "/src/state/session.ts"];
    const [{ useTableSelection }, { useSession }] = await Promise.all(paths.map(p => import(/* @vite-ignore */ p)));
    const { selection: { value }, viewId } = useTableSelection.getState();
    const ops = Object.values(useSession.getState().ops) as { state: string; labelKey: string }[];
    return { ids: value.kind === "ids" ? [...value.ids].sort((a: number, b: number) => a - b) : "all", viewId: viewId ?? null, opsDone: ops.filter(o => o.labelKey === "op-remove" && o.state === "done").length };
  });
}
const selected = async (page: Page) => (await table(page)).ids;
async function clickRow(page: Page, k: number, shift = false) {
  await grid(page).click({ position: { x: 225, y: 43 + 28 * k }, modifiers: shift ? ["Shift"] : [] });
}
/** „In Tabelle zeigen“ of the visualisation window. */
const showInTable = (urlId: number) => invoke(viz, "viz.focusInMain", { urlId });
async function confirmRemoval(page: Page) {
  await page.getByRole("dialog").getByRole("button", { name: "Remove", exact: true }).click();
  await expect.poll(async () => (await table(page)).opsDone, { timeout: 20_000 }).toBe(1);
}

test.beforeEach(async ({ page, context }) => {
  bridge = await startBridge(); expect(bridge, "os-app-bridge is required").not.toBeNull();
  server = createServer((request, response) => { response.setHeader("Content-Type", "text/html"); response.end(`<html><head><title>${request.url}</title></head><body>${request.url}</body></html>`); });
  await new Promise<void>(resolve => server.listen(0, "127.0.0.1", resolve));
  const address = server.address(); if (!address || typeof address === "string") throw new Error("Fixture server has no port");
  base = `http://127.0.0.1:${address.port}`;
  await page.goto(`/?bridge=${encodeURIComponent(bridge!.url)}`);
  await invoke(page, "crawl.start", { source: { kind: "list", items: names(1, COUNT).map(p => base + p), label: "jump-once" }, scope: "domain" });
  await expect(page.getByText(`Showing: ${COUNT} of ${COUNT}`, { exact: true })).toBeVisible({ timeout: 30_000 });
  // The automatic analysis rebuilds the view; selections are made after it.
  await expect(page.getByTestId("analysis-feedback")).toHaveText("Analysis completed", { timeout: 30_000 });
  await expect(grid(page).locator('[role=row][aria-busy="true"]')).toHaveCount(0);
  viz = await context.newPage();
  await viz.goto(`/viz.html?bridge=${encodeURIComponent(bridge!.url)}`);
  await page.bringToFront();
});
test.afterEach(async () => {
  await bridge?.stop(); bridge = null;
  await new Promise<void>(resolve => { server.close(() => resolve()); server.closeAllConnections(); });
});

// spec: UI-090
// spec: UI-114
test("jump from the visualisation window, mark seven, sort, Remove: exactly the seven are gone", async ({ page }) => {
  const all = await inCore(page); expect([...all.keys()].sort()).toEqual(names(1, COUNT));
  const target = all.get("/p01")!;
  await showInTable(target);
  await expect.poll(() => selected(page)).toEqual([target]);
  // Rows 3 to 9 on screen, by click and Shift+click.
  await clickRow(page, 2); await clickRow(page, 8, true);
  await expect.poll(async () => (await selected(page)).length).toBe(7);
  const marked = await selected(page) as number[]; expect(marked).not.toContain(target);
  const before = (await table(page)).viewId;
  await grid(page).click({ position: { x: 225, y: 12 } });
  await expect.poll(async () => (await table(page)).viewId).not.toBe(before);
  await expect(grid(page).locator('[role=row][aria-busy="true"]')).toHaveCount(0);
  await expect(page.getByText(/7 selected/)).toBeVisible();
  await page.keyboard.press("Shift+F10");
  await page.getByRole("menuitem", { name: "Remove", exact: true }).click();
  await expect(page.getByText("Remove 7 selected URLs from this crawl?")).toBeVisible();
  await confirmRemoval(page);
  const left = [...all].filter(([, id]) => !marked.includes(id)).map(([path]) => path).sort();
  expect(left).toHaveLength(COUNT - 7);
  expect([...(await inCore(page)).keys()].sort()).toEqual(left);
});

// spec: UI-090
// spec: UI-114
test("a jump while the Remove dialog is open does not change what is removed", async ({ page }) => {
  const all = await inCore(page); const target = all.get("/p12")!;
  await clickRow(page, 1); await clickRow(page, 3, true);
  await expect.poll(async () => (await selected(page)).length).toBe(3);
  const marked = await selected(page) as number[]; expect(marked).not.toContain(target);
  await page.keyboard.press("Shift+F10");
  await page.getByRole("menuitem", { name: "Remove", exact: true }).click();
  await expect(page.getByText("Remove 3 selected URLs from this crawl?")).toBeVisible();
  await showInTable(target);
  await expect.poll(() => selected(page)).toEqual([target]);
  await confirmRemoval(page);
  const left = [...all].filter(([, id]) => !marked.includes(id)).map(([path]) => path).sort();
  expect([...(await inCore(page)).keys()].sort()).toEqual(left);
});
