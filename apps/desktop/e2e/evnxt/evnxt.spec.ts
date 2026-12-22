// EV-06 gegen die echte Bridge: evnxt-Konto verbinden, zustimmen, senden, anhalten, fortsetzen, Stand ansehen, trennen und einen Cloud
// Crawl starten (12-evnxt.md). Dienst ist nur der Mock auf Loopback; Geheimnisse der Bridge liegen im Arbeitsspeicher (C13).
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test as base, type Alpha } from "../alpha/fixture";
import { KEY_BAD, KEY_GOOD, KEY_GOOD_NEW, startEvnxtMock, type EvnxtMock } from "./mock";

// Der Mock startet vor der Bridge, weil sie die Dienstadresse aus der Umgebung erbt (INTEG-019).
const test = base.extend<{ mock: EvnxtMock }>({
  mock: [async ({}, use) => {
    const mock = await startEvnxtMock();
    process.env.OPENSPIDER_API_BASE_EVNXT = mock.base;
    await use(mock);
    delete process.env.OPENSPIDER_API_BASE_EVNXT;
    await mock.stop();
  }, { auto: true }],
});

async function openEntry(page: Page) {
  await page.evaluate(async () => {
    const path = "/src/features/integrations/store.ts";
    (await import(/* @vite-ignore */ path)).openApiAccess("evnxt");
  });
  const dialog = page.getByRole("dialog", { name: "API access" });
  await expect(dialog).toBeVisible();
  return dialog;
}
async function connect(page: Page, key: string) {
  const dialog = await openEntry(page);
  const fresh = dialog.getByRole("button", { name: "Use a different key…" });
  if (await fresh.isVisible()) await fresh.click();
  await dialog.getByLabel("API key from evnxt").fill(key);
  await dialog.getByLabel("API key from evnxt").press("Enter");
  await expect(dialog.getByTestId("integ-status-evnxt")).toHaveText("Connected (Muster GmbH)");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
}
async function axe(page: Page, scope = "[role='dialog']") {
  const result = await new AxeBuilder({ page }).include(scope).analyze();
  expect(result.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}
/** Startet einen Cloud Crawl über die Kopfzeile und wartet auf sein Ende. */
async function cloudCrawl(alpha: Alpha, url?: string) {
  const { page } = alpha;
  await page.getByText("Cloud Crawl", { exact: true }).click();
  await expect(page.getByRole("checkbox", { name: "Cloud Crawl" })).toBeChecked();
  await alpha.startFromHeader(url);
  const start = page.getByRole("dialog", { name: "Start a Cloud Crawl" });
  await expect(start.getByText("The crawl runs on this computer; keep it switched on until the crawl is finished.")).toBeVisible();
  await expect(start.getByTestId("evnxt-changes")).toContainText("Save the source code of the pages: on");
  await axe(page);
  await start.getByRole("button", { name: "Start crawl" }).click();
  await alpha.waitCompleted();
}
/** Öffnet das Formular über die Meldung am Ende des Cloud Crawls, stimmt zu und bestätigt die Loopback-Adresse. */
async function prepare(page: Page) {
  await page.getByRole("region", { name: "evnxt messages" }).getByRole("button", { name: "Send to the cloud…" }).click();
  const flow = page.getByRole("dialog", { name: "Send crawl data to evnxt" });
  await expect(flow.getByTestId("evnxt-kinds").getByRole("listitem")).toHaveCount(9);
  await axe(page);
  await flow.getByRole("button", { name: "Agree and continue" }).click();
  const form = page.getByRole("dialog", { name: "Send to the cloud" });
  await expect(form.getByTestId("evnxt-recipient")).toHaveText("Recipient: evnxt, account Muster GmbH");
  const send = form.getByRole("button", { name: "Send", exact: true });
  await expect(send).toBeDisabled();
  await expect(form.getByTestId("evnxt-ready")).toContainText("Confirm the notes above.");
  await form.getByText(/The start URL is a private or local address/).click();
  await expect(send).toBeEnabled();
  await axe(page);
  return { form, send };
}

// spec: CLOUD-001
// spec: CLOUD-002
test("Ohne Konto nichts zu sehen und keine Anfrage; falscher Schlüssel, verbinden mit genau einer Anfrage, trennen", async ({ alpha, mock }) => {
  const { page } = alpha;
  await alpha.open();
  await expect(page.getByText("Cloud Crawl", { exact: true })).toHaveCount(0);
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  expect(mock.requests).toEqual([]);
  const dialog = await openEntry(page);
  const status = dialog.getByTestId("integ-status-evnxt");
  await expect(status).toHaveText("Not connected");
  await axe(page);
  await dialog.getByLabel("API key from evnxt").fill(KEY_BAD);
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(status).toHaveText("Error: 401 The key is not valid. Check it in evnxt and enter it again.");
  mock.requests.length = 0;
  await dialog.getByLabel("API key from evnxt").fill(KEY_GOOD);
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(status).toHaveText("Connected (Muster GmbH)");
  expect(mock.requests).toEqual(["GET /account"]);
  await expect(dialog.getByTestId("evnxt-websites")).toContainText("Quota: 3 of 100 used (uploads per month).");
  await axe(page);
  const seen = await page.evaluate(() => document.documentElement.outerHTML + JSON.stringify({ ...localStorage }) + JSON.stringify({ ...sessionStorage }));
  expect(seen).not.toContain(KEY_GOOD);
  await expect(page.getByText("Cloud Crawl", { exact: true })).toHaveCount(1);
  await dialog.getByRole("button", { name: "Disconnect" }).click();
  await expect(status).toHaveText("Not connected");
  await expect(page.getByText("Cloud Crawl", { exact: true })).toHaveCount(0);
});

// spec: CLOUD-010
// spec: CLOUD-013
// spec: CLOUD-017
// spec: CLOUD-018
test("Cloud Crawl starten, zustimmen, senden, Stand und Auswertung in der Crawl-Verwaltung", async ({ alpha, mock }) => {
  test.setTimeout(150_000);
  const { page } = alpha;
  await alpha.open();
  await connect(page, KEY_GOOD);
  await cloudCrawl(alpha);
  await expect(page.getByRole("checkbox", { name: "Cloud Crawl" })).not.toBeChecked();
  const { send } = await prepare(page);
  expect(mock.requests.filter((r) => !r.startsWith("GET"))).toEqual([]);
  await send.click();
  const progress = page.getByRole("dialog", { name: "Sending to evnxt" });
  await expect(progress.getByTestId("evnxt-send-state")).toContainText("Uploaded.", { timeout: 30_000 });
  await axe(page);
  expect(mock.uploads.map((u) => [u.website, u.state])).toEqual([["37", "received"]]);
  await progress.getByRole("button", { name: "Close" }).click();
  await page.evaluate(async () => {
    const path = "/src/ui/actions.ts";
    (await import(/* @vite-ignore */ path)).runAction("crawls.manage");
  });
  const manage = page.getByRole("dialog", { name: "Manage crawls…" });
  await expect(manage.getByRole("columnheader", { name: "Cloud" })).toBeVisible();
  await manage.getByRole("checkbox", { name: /^Select: / }).first().check();
  const panel = manage.getByTestId("evnxt-panel");
  await expect(panel).toContainText("Uploaded, waiting for processing");
  // Der Kern fragt den Stand frühestens nach 30 s wieder ab (CLOUD-013).
  mock.setState("ready");
  await expect(panel.getByRole("button", { name: "Open in evnxt" })).toBeVisible({ timeout: 75_000 });
  await expect(panel).toContainText("127.0.0.1: Ready");
  await axe(page);
});

// spec: CLOUD-012
test("Schlüssel während der Übertragung widerrufen: angehalten; neuer Schlüssel desselben Kontos setzt fort", async ({ alpha, mock }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await connect(page, KEY_GOOD);
  await cloudCrawl(alpha);
  const { send } = await prepare(page);
  mock.holdAfter(1);
  await send.click();
  const progress = page.getByRole("dialog", { name: "Sending to evnxt" });
  await expect(progress.getByTestId("evnxt-bytes")).toBeVisible({ timeout: 30_000 });
  await progress.getByRole("button", { name: "Continue in the background" }).click();
  const status = page.getByTestId("evnxt-status");
  await expect(status).toContainText("evnxt: Upload");
  // Die App bleibt bedienbar.
  await alpha.selectTab("Response Codes");
  mock.revoke(KEY_GOOD);
  mock.release();
  await expect(status).toHaveText("evnxt: on hold");
  await status.click();
  await expect(progress.getByTestId("evnxt-send-state")).toContainText("the key is no longer valid");
  await axe(page);
  await progress.getByRole("button", { name: "Open API access" }).click();
  await page.getByRole("dialog", { name: "API access" }).getByRole("button", { name: "Cancel" }).click();
  await connect(page, KEY_GOOD_NEW);
  const before = mock.requests.filter((r) => r.startsWith("PUT")).length;
  await status.click();
  await progress.getByRole("button", { name: "Resume sending" }).click();
  await expect(progress.getByTestId("evnxt-send-state")).toContainText("Uploaded.", { timeout: 30_000 });
  expect(mock.uploads).toHaveLength(1);
  expect(mock.requests.filter((r) => r.startsWith("PUT")).slice(before).some((r) => r.endsWith("/parts/1"))).toBe(false);
});

// spec: CLOUD-012
// spec: UI-113
test("Abbrechen während der Übertragung; Tastatur und Fokus im Dialog", async ({ alpha, mock }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await connect(page, KEY_GOOD);
  await cloudCrawl(alpha);
  const { send } = await prepare(page);
  mock.holdAfter(1);
  await send.focus();
  await page.keyboard.press("Enter");
  const progress = page.getByRole("dialog", { name: "Sending to evnxt" });
  const cancel = progress.getByRole("button", { name: "Cancel sending" });
  await expect(progress.getByTestId("evnxt-bytes")).toBeVisible({ timeout: 30_000 });
  await cancel.focus();
  await page.keyboard.press("Enter");
  mock.release();
  await expect(progress.getByTestId("evnxt-send-state")).toHaveText("Sending was cancelled.");
  await expect(progress.getByTestId("evnxt-send-state")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(progress).toHaveCount(0);
  await expect(page.getByTestId("evnxt-status")).toHaveCount(0);
  expect(mock.uploads.some((u) => u.state === "received")).toBe(false);
});

// spec: UI-002
test("Schmales Fenster und dunkles Design: Sendedialog ohne waagerechtes Rollen, axe ohne Befund", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await page.setViewportSize({ width: 480, height: 640 });
  await page.emulateMedia({ colorScheme: "dark" });
  await alpha.open();
  await connect(page, KEY_GOOD);
  await cloudCrawl(alpha);
  const { form } = await prepare(page);
  // Ohne die 1 Pixel breiten, unsichtbaren Eingabefelder der Auswahl-Bausteine (React Aria, `VisuallyHidden`).
  const wide = await form.evaluate((el) => [...el.querySelectorAll<HTMLElement>("*")].filter((x) => x.scrollWidth > x.clientWidth + 1 && getComputedStyle(x).overflowX !== "visible" && x.clientWidth > 1).map((x) => x.className));
  expect(wide).toEqual([]);
  const [box, view] = [await form.boundingBox(), page.viewportSize()!];
  expect(box!.x).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width).toBeLessThanOrEqual(view.width);
});

// spec: CLOUD-011
test("Rückfrage zu Cookies und eigenen Headern: ohne Werte gezeigt, „Nicht senden“ überträgt nichts, „Trotzdem senden“ schon", async ({ alpha, mock }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  const cookie = "besucher4711abcdef0815";
  const env = "staging1";
  const site = createServer((req, res) => {
    if (req.url !== "/") { res.writeHead(404); res.end(); return; }
    res.writeHead(200, { "content-type": "text/html; charset=utf-8", "set-cookie": `visitor=${cookie}; Path=/` });
    res.end(`<!doctype html><html lang="en"><head><title>Shop</title></head><body><h1>Shop</h1><p data-visitor="${cookie}">Build ${env}</p></body></html>`);
  });
  await new Promise<void>((ok) => site.listen(0, "127.0.0.1", ok));
  try {
    await alpha.open();
    await alpha.useProfile("evnxt-question", { extraction: { cookies: true }, http: { headers: [{ name: "X-Env", value: env, host: null }] } });
    await connect(page, KEY_GOOD);
    await cloudCrawl(alpha, `http://127.0.0.1:${(site.address() as AddressInfo).port}/`);
    const { send } = await prepare(page);
    await send.click();
    const progress = page.getByRole("dialog", { name: "Sending to evnxt" });
    const state = progress.getByTestId("evnxt-send-state");
    await expect(state).toContainText("contains values that may be confidential", { timeout: 30_000 });
    await expect(progress).toContainText(/Value of your own header X-Env: \d+ in page_html\./);
    await expect(progress).toContainText(/Cookie value from the website: \d+ in page_html\./);
    const shown = await progress.innerText();
    expect(shown).not.toContain(cookie);
    expect(shown).not.toContain(env);
    await axe(page);
    await progress.getByRole("button", { name: "Do not send" }).click();
    await expect(state).toHaveText("Sending was cancelled.");
    expect(mock.requests.filter((r) => !r.startsWith("GET"))).toEqual([]);

    await progress.getByRole("button", { name: "Send again…" }).click();
    const form = page.getByRole("dialog", { name: "Send to the cloud" });
    await form.getByText(/The start URL is a private or local address/).click();
    await form.getByRole("button", { name: "Send", exact: true }).click();
    await progress.getByRole("button", { name: "Send anyway" }).click({ timeout: 30_000 });
    await expect(state).toContainText("Uploaded.", { timeout: 30_000 });
    expect(mock.uploads.map((u) => u.state)).toEqual(["received"]);
  } finally {
    site.closeAllConnections();
    await new Promise<void>((ok) => site.close(() => ok()));
  }
});

// spec: CLOUD-015
// spec: CLOUD-017
test("Aufgabe: Senden einschalten, zustimmen, speichern, wieder öffnen und ausschalten", async ({ alpha, mock }) => {
  const { page } = alpha;
  await alpha.open();
  await connect(page, KEY_GOOD);
  await page.evaluate(async () => {
    const path = "/src/ui/actions.ts";
    (await import(/* @vite-ignore */ path)).runAction("tasks.open");
  });
  await page.getByRole("button", { name: "Add task", exact: true }).click();
  const editor = (name: string) => page.getByRole("dialog", { name, exact: true });
  const files = async (dialog: ReturnType<typeof editor>) => {
    await dialog.getByRole("tab", { name: "Exports", exact: true }).click();
    await dialog.getByRole("tab", { name: "Local files", exact: true }).click();
    return dialog.getByTestId("evnxt-task");
  };
  const add = editor("Add task");
  await add.getByRole("textbox", { name: "Task name", exact: true }).fill("evnxt nightly");
  // Ausgeschaltet: Der Test darf keinen Eintrag im Planer des Betriebssystems anlegen.
  await add.getByText("Enabled", { exact: true }).click();
  await expect(add.getByRole("checkbox", { name: "Enabled", exact: true })).not.toBeChecked();
  await add.getByRole("tab", { name: "Spider", exact: true }).click();
  await add.getByRole("textbox", { name: "Start URL / source", exact: true }).fill("https://www.example.org/");
  let section = await files(add);
  await section.getByText("Send finished crawls of this task to evnxt").click();
  await expect(section.getByRole("combobox")).toHaveValue("35");
  await expect(section).toContainText("Recipient: evnxt, account Muster GmbH");
  await axe(page, "[data-testid='evnxt-task']");
  await section.getByRole("button", { name: "Read and agree…" }).click();
  const flow = page.getByRole("dialog", { name: "Send crawl data to evnxt" });
  await expect(flow.getByTestId("evnxt-kinds").getByRole("listitem")).toHaveCount(9);
  await flow.getByRole("button", { name: "Agree", exact: true }).click();
  await expect(section.getByRole("button", { name: "Read and agree…" })).toHaveCount(0);
  await add.getByRole("button", { name: "Save", exact: true }).click();
  await expect(add).toHaveCount(0);

  const stored = async () => {
    const [info] = await alpha.invoke<{ id: string }[]>("tasks.list");
    return { id: info!.id, evnxt: (await alpha.invoke<{ evnxt?: unknown }>("tasks.get", { id: info!.id })).evnxt ?? null };
  };
  const { id, evnxt } = await stored();
  try {
    expect(evnxt).toEqual({ website: "35", acceptPublishWarning: false });
    await page.getByRole("checkbox", { name: /evnxt nightly/ }).check();
    await page.getByRole("button", { name: "Edit task", exact: true }).click();
    const edit = editor("Edit task");
    section = await files(edit);
    const on = section.getByRole("checkbox", { name: "Send finished crawls of this task to evnxt" });
    await expect(on).toBeChecked();
    await section.getByText("Send finished crawls of this task to evnxt").click();
    await expect(on).not.toBeChecked();
    await edit.getByRole("button", { name: "Save", exact: true }).click();
    await expect(edit).toHaveCount(0);
    expect((await stored()).evnxt).toBeNull();
    expect(mock.requests.filter((r) => !r.startsWith("GET"))).toEqual([]);
  } finally {
    await alpha.invoke("tasks.delete", { id });
  }
});
