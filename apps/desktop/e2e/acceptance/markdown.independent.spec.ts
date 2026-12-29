// Unabhängige Abnahme OUT-289 im Browser: Ansicht „Markdown“ mit dem echten Kern (os-app-bridge) und einem echten Crawl, der
// Vergleich mit gerendertem HTML im Prüfaufbau e2e/detail-fach. Quellen: 06 OUT-289, 05 UI-041, UI-125.
// acceptance: independent
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { expect, test, type Page } from "@playwright/test";
import { startBridge } from "../support/bridge";

const SCENE = "/e2e/detail-fach/index.html";
const PAGE = `<!doctype html><html><head><meta charset="utf-8"><title>Rad</title></head><body><nav>NAVI</nav>
<main><h1>Größe</h1><p>Ein <b>schönes</b> <a href="/x">Rad</a> &lt;script&gt;</p></main><footer>FUSS</footer></body></html>`;

const pick = (page: Page, role: "radio" | "checkbox", name: string) => page.getByRole(role, { name, exact: true }).locator("xpath=ancestor::label[1]").click();
async function source(page: Page) {
  const tab = page.locator('[data-tab-id="source"]');
  if (await tab.isVisible()) await tab.click();
  else { await page.getByRole("button", { name: "More detail tabs" }).click(); await page.getByRole("menuitem", { name: "View Source", exact: true }).click(); }
  await expect(page.getByRole("tabpanel", { name: "View Source" })).toBeVisible();
  await pick(page, "radio", "Markdown");
}
const left = (page: Page) => page.locator('[data-side="left"] .cm-content');
const invoke = (page: Page, cmd: string, args?: unknown) => page.evaluate(([cmd, args]) =>
  (window as unknown as { fachInvoke: (c: string, a?: unknown) => Promise<unknown> }).fachInvoke(cmd as string, args), [cmd, args] as const);
/** Merkt sich, was in die Zwischenablage ginge; die echte ist im Browser ohne Freigabe gesperrt. */
const watchClipboard = (page: Page) => page.addInitScript(() => {
  const copied: string[] = []; Object.assign(window, { copied });
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: (text: string) => { copied.push(text); return Promise.resolve(); } } });
});
const copied = (page: Page) => page.evaluate(() => (window as unknown as { copied: string[] }).copied);

// spec: OUT-289
// spec: UI-041
// spec: UI-125
// acceptance: independent
test("Markdown einer gecrawlten Seite: umschalten, kopieren, speichern, Schalter nach dem Neuladen", async ({ page }) => {
  const requests: string[] = [];
  const site = createServer((request, response) => { requests.push(request.url ?? ""); response.writeHead(request.url === "/" ? 200 : 404, { "content-type": "text/html; charset=utf-8" }); response.end(request.url === "/" ? PAGE : ""); });
  await new Promise<void>(resolve => site.listen(0, "127.0.0.1", resolve));
  const base = `http://127.0.0.1:${(site.address() as AddressInfo).port}/`;
  const bridge = await startBridge();
  try {
    test.skip(!bridge, "braucht den echten Kern (os-app-bridge)");
    await watchClipboard(page);
    const scene = `${SCENE}?bridge=${encodeURIComponent(bridge!.url)}&url=1`;
    await page.goto(scene);
    await page.waitForFunction(() => "fachInvoke" in window);
    const dto = await invoke(page, "config.get") as { config: { extraction: object } };
    await invoke(page, "config.set", { ...dto, config: { ...dto.config, extraction: { ...dto.config.extraction, store_html: true } } });
    await invoke(page, "crawl.start", { source: { kind: "spider", url: base }, scope: "folder" });
    await source(page);
    await expect(left(page)).toContainText("# Größe", { timeout: 20_000 });
    await expect(left(page)).toContainText("**schönes**");
    await expect(left(page)).not.toContainText("NAVI");
    const before = requests.length;

    await page.getByRole("button", { name: "Copy", exact: true }).click();
    await expect.poll(() => copied(page)).toHaveLength(1);
    const text = (await copied(page))[0]!;
    expect(text.startsWith("# Größe\n\nEin **schönes** ")).toBe(true);
    expect(text).toContain(`[Rad](${base}x)`);
    const download = page.waitForEvent("download");
    await page.getByRole("button", { name: "Save as .md" }).click();
    const file = await download;
    expect(file.suggestedFilename()).toMatch(/\.md$/);
    expect(await readFile(await file.path(), "utf8")).toBe(text);

    await pick(page, "checkbox", "Content area only");
    await expect(left(page)).toContainText("NAVI"); await expect(left(page)).toContainText("FUSS");
    await pick(page, "checkbox", "Add page details at the top");
    await expect(left(page)).toContainText("status_code: 200");
    await expect.poll(async () => JSON.stringify(await invoke(page, "uistate.load")), { timeout: 10_000 }).toMatch(/"contentArea":false.*"frontMatter":true|"frontMatter":true.*"contentArea":false/);
    await page.goto(scene);
    await source(page);
    await expect(page.getByRole("checkbox", { name: "Content area only" })).not.toBeChecked();
    await expect(page.getByRole("checkbox", { name: "Add page details at the top" })).toBeChecked();
    await expect(left(page)).toContainText("NAVI");
    expect(requests.length, "die Ansicht ruft die Seite nicht erneut ab").toBe(before);
  } finally {
    await bridge?.stop();
    await new Promise<void>((resolve, reject) => site.close(error => error ? reject(error) : resolve()));
  }
});

// spec: OUT-289
// spec: UI-041
// acceptance: independent
test("Markdown vergleicht Original und gerenderte Fassung zeilenweise", async ({ page }) => {
  await page.goto(`${SCENE}?url=1`);
  await source(page);
  await expect(left(page)).toContainText("# ");
  await pick(page, "checkbox", "Show differences");
  await expect(page.getByTestId("diff-summary")).toHaveText(/^\+\d+ \/ −\d+ lines$/);
  await expect(page.locator('[data-side="right"] .os-src-line-added').first()).toBeVisible();
  const calls = await page.evaluate(() => (window as unknown as { fach: { core: { calls: { cmd: string; args: unknown }[] } } }).fach.core.calls.filter(c => c.cmd === "detail.sourceDiff").map(c => c.args));
  expect(calls.at(-1)).toMatchObject({ mode: "lines", markdown: { contentArea: true, frontMatter: false } });
});
