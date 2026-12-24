// Unabhängige Abnahme EV-06, „Cloud Crawl“ aus Sicht des Nutzers (12-evnxt.md CLOUD-001, CLOUD-002, CLOUD-010, CLOUD-012, CLOUD-013,
// CLOUD-017, CLOUD-018; 05 UI-120, UI-121, UI-126).
// acceptance: independent
// Alles echt außer dem Dienst: Frontend, Kern (Bridge `os-app-bridge`), ein Crawl gegen einen Loopback-Server dieser Datei. Der Dienst
// ist ein eigener kleiner Server nach Abschnitt F des Vertrags (`OPENSPIDER_API_BASE_EVNXT`, INTEG-019, nur in Testbuilds wirksam).
// Eingaben sind echte Klicks und Tasten.
import { spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, test as base, type Locator, type Page } from "@playwright/test";
import { bridgeBinary } from "../support/bridge";

const KEY = "evx-e2e-5b8d1f3a7c";

base.setTimeout(120_000);

interface Upload { id: string; website: string; request: Record<string, unknown>; parts: Map<number, Buffer>; state: string }
class Service {
  requests: { method: string; path: string }[] = [];
  uploads: Upload[] = [];
  /** Hält Teile ab dieser Nummer zurück, bis `release()` gerufen wird. */
  holdFrom = Infinity;
  partBytes = 8_000_000;
  private held: (() => void)[] = [];
  private server!: Server;
  base = "";

  async start() {
    this.server = createServer((req, res) => {
      const body: Buffer[] = [];
      req.on("data", (d: Buffer) => body.push(d));
      req.on("error", () => undefined);
      req.on("end", () => {
        const path = (req.url ?? "").replace("/api/v1", "");
        const method = req.method ?? "";
        this.requests.push({ method, path });
        const reply = (status: number, data: unknown) => { res.writeHead(status, { "content-type": "application/json" }); res.end(JSON.stringify(data)); };
        const fail = (status: number, code: string) => reply(status, { error: { code, message: `service says ${code}`, fields: {} } });
        if (req.headers.authorization !== `Bearer ${KEY}`) return fail(401, "unauthenticated");
        if (path === "/account") {
          return reply(200, { data: {
            account: { id: 17, name: "Muster GmbH" }, scopes: ["crawl:read", "crawl:write"],
            websites: [
              { id: 35, name: "Lokale Website", domain: "127.0.0.1", uploads_allowed: true, quota: { used: this.done().length, limit: 10, unit: "uploads_per_month", renews_at: "2027-01-01T12:00:00+01:00" } },
              { id: 36, name: "Anderer Kunde mit einem wirklich sehr langen Namen GmbH & Co. KG", domain: "example.org", uploads_allowed: true, quota: null },
            ],
            uploads: { max_bytes: 2_000_000_000, max_unpacked_bytes: 20_000_000_000, part_bytes: this.partBytes },
          } });
        }
        const announce = /^\/websites\/(\d+)\/crawl-uploads$/.exec(path);
        if (method === "POST" && announce) {
          const u: Upload = { id: randomUUID(), website: announce[1]!, request: JSON.parse(Buffer.concat(body).toString()), parts: new Map(), state: "announced" };
          this.uploads.push(u);
          return reply(201, { data: this.view(u) });
        }
        const one = /^\/crawl-uploads\/([^/]+)(?:\/(parts|complete)(?:\/(\d+))?)?$/.exec(path);
        const u = this.uploads.find((x) => x.id === one?.[1]);
        if (!u) return fail(404, "not_found");
        if (method === "PUT") {
          const n = Number(one![3]);
          const store = () => { u.parts.set(n, Buffer.concat(body)); reply(200, { data: this.view(u) }); };
          if (n >= this.holdFrom) { this.held.push(store); return; }
          return store();
        }
        if (method === "DELETE") { u.state = "aborted"; return reply(200, { data: this.view(u) }); }
        if (method === "POST") {
          const file = this.file(u);
          if (createHash("sha256").update(file).digest("hex") !== u.request.sha256) return fail(422, "checksum_mismatch");
          u.state = "received";
        }
        return reply(200, { data: this.view(u) });
      });
    });
    await new Promise<void>((ok) => this.server.listen(0, "127.0.0.1", ok));
    this.base = `http://127.0.0.1:${(this.server.address() as AddressInfo).port}`;
  }
  file(u: Upload) { return Buffer.concat([...u.parts.keys()].sort((a, b) => a - b).map((n) => u.parts.get(n)!)); }
  done() { return this.uploads.filter((u) => u.state === "received"); }
  writes() { return this.requests.filter((r) => r.method !== "GET"); }
  release() { this.holdFrom = Infinity; for (const f of this.held.splice(0)) f(); }
  dropHeld() { this.holdFrom = Infinity; this.held = []; }
  private view(u: Upload) {
    const total = Math.ceil(Number(u.request.size_bytes) / this.partBytes);
    const open = u.state === "announced";
    const confirmed = open ? [...u.parts.keys()].sort((a, b) => a - b) : [];
    const next = open ? Array.from({ length: total }, (_, i) => i + 1).find((n) => !u.parts.has(n)) ?? null : null;
    return { upload_id: u.id, website_id: Number(u.website), state: u.state, part_bytes: this.partBytes, parts: total, confirmed_parts: confirmed, next_part: next,
      expires_at: new Date(Date.now() + 24 * 3600_000).toISOString(), reason: null, message: null, report_url: null };
  }
  async stop() { this.dropHeld(); this.server.closeAllConnections(); await new Promise((ok) => this.server.close(ok)); }
}

interface Rig {
  service: Service;
  start: string;
  home: string;
  /** Alles, was das Fenster vom Kern empfangen hat. */
  received: string[];
  hits(): number;
  open(page: Page, look?: { lang?: "de" | "en"; theme?: "light" | "dark" }): Promise<void>;
  /** Beendet den Kern (wie ein Absturz) und startet ihn mit demselben Datenordner neu. */
  restart(): Promise<void>;
}

const test = base.extend<{ rig: Rig }>({
  rig: async ({}, use) => {
    const service = new Service();
    await service.start();
    let hits = 0;
    const site = createServer((req, res) => {
      hits++;
      const path = (req.url ?? "/").split("?")[0]!;
      if (path === "/robots.txt" || path === "/sitemap.xml") { res.writeHead(404); return res.end(); }
      const n = path === "/" ? 0 : Number(/^\/seite\/(\d+)$/.exec(path)?.[1] ?? 0);
      // Zufälliger Text, damit die gepackte Datei aus mehreren Teilen besteht.
      const noise = Array.from({ length: 60 }, (_, i) => createHash("sha256").update(`${n}:${i}`).digest("hex")).join(" ");
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      res.end(`<!doctype html><title>Seite ${n}</title><h1>Seite ${n}</h1><p>${noise}</p>${n < 8 ? `<a href="/seite/${n + 1}">weiter</a>` : ""}`);
    });
    await new Promise<void>((ok) => site.listen(0, "127.0.0.1", ok));
    const home = mkdtempSync(join(tmpdir(), "os-ev06-"));
    let stop = async () => undefined as void;
    let url = "";
    const launch = async () => {
      if (!existsSync(bridgeBinary())) throw new Error("os-app-bridge fehlt (cargo build -p os-app --features e2e-bridge --bin os-app-bridge)");
      const env: NodeJS.ProcessEnv = { ...process.env, OPENSPIDER_API_BASE_EVNXT: service.base, OPENSPIDER_SECRET_STORE: "memory" };
      delete env.OPENSPIDER_EVNXT_KEY;
      const child = spawn(bridgeBinary(), ["--home", home], { stdio: ["ignore", "pipe", "inherit"], env });
      const info = await new Promise<{ port: number; token: string }>((ok, no) => {
        let buf = "";
        child.stdout.on("data", (d: Buffer) => { buf += d.toString(); const nl = buf.indexOf("\n"); if (nl >= 0) ok(JSON.parse(buf.slice(0, nl))); });
        child.on("exit", () => no(new Error("Bridge beendet sich vorzeitig")));
      });
      url = `ws://127.0.0.1:${info.port}/?token=${info.token}`;
      stop = async () => { const gone = new Promise((ok) => child.on("exit", ok)); child.kill("SIGKILL"); await gone; };
    };
    await launch();
    const received: string[] = [];
    await use({
      service, home, received,
      start: `http://127.0.0.1:${(site.address() as AddressInfo).port}/`,
      hits: () => hits,
      async open(page, look = {}) {
        page.on("websocket", (ws) => ws.on("framereceived", (f) => received.push(f.payload.toString())));
        await page.goto(`/?bridge=${encodeURIComponent(url)}`);
        await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true");
        await invoke(page, "settings.set", { patch: { general: { language: look.lang ?? "de" }, appearance: { theme: look.theme ?? "light" } } });
        await expect(page.locator("html")).toHaveAttribute("lang", look.lang ?? "de");
      },
      async restart() { await stop(); await launch(); },
    });
    await stop();
    await service.stop();
    site.closeAllConnections();
    await new Promise((ok) => site.close(ok));
    rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  },
});

const invoke = (page: Page, cmd: string, args?: unknown): Promise<unknown> => page.evaluate(async ({ cmd, args }) => {
  const path = "/src/ipc/client.ts";
  const { client } = await import(/* @vite-ignore */ path);
  return client.invoke(cmd, args);
}, { cmd, args });
/** Menüpunkt des nativen Menüs, das es im Browser nicht gibt. */
const menu = (page: Page, action: string) => page.evaluate(async (action) => {
  const path = "/src/ui/actions.ts";
  const { runAction } = await import(/* @vite-ignore */ path);
  runAction(action);
}, action);

const T = {
  de: { access: "API-Zugriff", connect: "Verbinden", close: /^(Abbrechen|Schließen)$/, crawl: "Crawl starten", go: "Starten", action: "An die Cloud senden…", agree: "Zustimmen und weiter", send: "Senden", hide: "Im Hintergrund weiter", done: /Übertragen/ },
  en: { access: "API access", connect: "Connect", close: /^(Cancel|Close)$/, crawl: /start crawl/i, go: "Start", action: "Send to the cloud…", agree: /agree/i, send: "Send", hide: /background/i, done: /Uploaded/ },
} as const;
type Lang = keyof typeof T;

async function connect(page: Page, lang: Lang = "de") {
  await menu(page, "integrations.open");
  const dialog = page.getByRole("dialog", { name: T[lang].access });
  await dialog.getByRole("tab", { name: /evnxt/ }).click();
  const field = dialog.locator("input[type=password]");
  await field.click();
  await page.keyboard.type(KEY);
  await dialog.getByRole("button", { name: T[lang].connect, exact: true }).click();
  await expect(page.getByTestId("integ-status-evnxt")).toContainText("Muster GmbH");
  return dialog;
}
async function cloudCrawl(page: Page, rig: Rig, lang: Lang = "de") {
  await page.getByLabel(lang === "de" ? "Start-URL" : "Start URL").fill(rig.start);
  await page.getByText("Cloud Crawl", { exact: true }).click();
  await expect(page.getByRole("checkbox", { name: "Cloud Crawl" })).toBeChecked();
  await page.getByTestId("crawl-header").getByRole("button", { name: T[lang].go, exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByTestId("evnxt-changes")).toBeVisible();
  return dialog;
}
/** Bis zum Sendedialog: Konto verbunden, Cloud Crawl fertig, Zustimmung erteilt. */
async function upToSendDialog(page: Page, rig: Rig, lang: Lang = "de") {
  const access = await connect(page, lang);
  await access.getByRole("button", { name: T[lang].close }).last().click();
  const start = await cloudCrawl(page, rig, lang);
  await start.getByRole("button", { name: T[lang].crawl }).click();
  await page.getByRole("button", { name: T[lang].action }).first().click({ timeout: 40_000 });
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: T[lang].agree }).click();
  await expect(dialog.getByRole("button", { name: T[lang].send, exact: true })).toBeVisible();
  return dialog;
}

function filesWith(dir: string, needle: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) return filesWith(p, needle);
    return readFileSync(p).includes(needle) ? [p] : [];
  });
}

// spec: CLOUD-001
// spec: CLOUD-002
// spec: CLOUD-010
// spec: CLOUD-017
// spec: CLOUD-018
// acceptance: independent
test("vom Verbinden bis zum gesendeten Crawl; der Schlüssel taucht nirgends auf", async ({ page, rig }) => {
  const consoleText: string[] = [];
  page.on("console", (m) => consoleText.push(m.text()));
  await rig.open(page);
  await page.waitForTimeout(500);
  await expect(page.locator("body")).not.toContainText(/evnxt|cloud/i);
  expect(rig.service.requests, "ohne Konto keine Anfrage").toEqual([]);

  const access = await connect(page);
  expect(rig.service.requests, "Verbinden ist genau eine Anfrage").toHaveLength(1);
  await expect(access.locator("input[type=password]")).toHaveCount(0);
  await expect(access.getByTestId("evnxt-websites")).toContainText("Uploads pro Monat");
  await access.getByRole("button", { name: T.de.close }).last().click();

  const start = await cloudCrawl(page, rig);
  await expect(start).toContainText("Der Crawl läuft auf diesem Rechner; er muss bis zum Ende eingeschaltet bleiben.");
  expect(rig.hits(), "vor dem Klick kein Abruf der Website").toBe(0);
  await start.getByRole("button", { name: T.de.crawl }).click();
  const offer = page.getByRole("button", { name: T.de.action }).first();
  await expect(offer).toBeVisible({ timeout: 40_000 });
  expect(rig.service.writes(), "nichts von selbst").toEqual([]);

  await offer.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByTestId("evnxt-kinds").getByRole("listitem")).toHaveCount(9);
  await dialog.getByRole("button", { name: T.de.agree }).click();
  const send = dialog.getByRole("button", { name: T.de.send, exact: true });
  await expect(dialog.getByRole("radio", { name: /127\.0\.0\.1/ })).toBeChecked();
  await expect(dialog).not.toContainText("example.org");
  await expect(send, "private Adresse nicht bestätigt").toBeDisabled();
  await dialog.getByText(/private oder lokale Adresse/).click();
  await expect(send).toBeEnabled();
  expect(rig.service.writes()).toEqual([]);
  await send.click();
  await expect(dialog.getByTestId("evnxt-send-state")).toContainText(T.de.done, { timeout: 30_000 });
  expect(rig.service.done()).toHaveLength(1);
  expect(rig.service.done()[0]!.website).toBe("35");

  await page.keyboard.press("Escape");
  await menu(page, "crawls.manage");
  const manage = page.getByRole("dialog");
  await expect(manage.getByRole("columnheader", { name: "Cloud" })).toBeVisible();
  await expect(manage.getByRole("table")).toContainText("Übertragen, wartet auf Auswertung");

  expect(rig.received.length).toBeGreaterThan(5);
  expect(rig.received.filter((f) => f.includes(KEY)), "Nachrichten des Kerns").toEqual([]);
  expect(await page.evaluate(() => document.documentElement.outerHTML + JSON.stringify({ ...localStorage }) + JSON.stringify({ ...sessionStorage }))).not.toContain(KEY);
  expect(consoleText.join("\n")).not.toContain(KEY);
  expect(filesWith(rig.home, KEY), "Datenordner").toEqual([]);
});

// spec: CLOUD-012
// acceptance: independent
test("Senden im Hintergrund, Absturz mittendrin, danach „Senden fortsetzen“", async ({ page, rig }) => {
  rig.service.partBytes = 4_096;
  await rig.open(page);
  const dialog = await upToSendDialog(page, rig);
  await dialog.getByText(/private oder lokale Adresse/).click();
  rig.service.holdFrom = 3;
  await dialog.getByRole("button", { name: T.de.send, exact: true }).click();
  await expect.poll(() => rig.service.uploads[0]?.parts.size ?? 0, { timeout: 30_000 }).toBe(2);
  await dialog.getByRole("button", { name: T.de.hide }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  // Bedienbar: Statusleiste zeigt das Senden, die Kopfzeile nimmt Eingaben an, die Verwaltung öffnet sich.
  await expect(page.getByTestId("evnxt-status")).toContainText("evnxt");
  await page.getByLabel("Start-URL").fill("http://127.0.0.1:1/neu");
  await expect(page.getByLabel("Start-URL")).toHaveValue("http://127.0.0.1:1/neu");

  rig.service.dropHeld();
  await rig.restart();
  const before = rig.service.requests.length;
  await rig.open(page);
  // Der Test-Schlüsselbund der Bridge ist flüchtig: dasselbe Konto neu verbinden.
  const access = await connect(page);
  await access.getByRole("button", { name: T.de.close }).last().click();
  await menu(page, "crawls.manage");
  const manage = page.getByRole("dialog");
  await manage.getByRole("table").getByRole("checkbox").nth(1).click();
  await expect(manage.getByRole("button", { name: "Verwerfen" })).toBeVisible();
  expect(rig.service.requests.slice(before).filter((r) => r.method === "PUT"), "nichts ohne Klick").toEqual([]);
  await manage.getByRole("button", { name: "Senden fortsetzen" }).click();
  await expect.poll(() => rig.service.done().length, { timeout: 30_000 }).toBe(1);
  expect(rig.service.uploads).toHaveLength(1);
  const again = rig.service.requests.slice(before).filter((r) => r.method === "PUT").map((r) => Number(r.path.split("/").at(-1)));
  expect(again).not.toContain(1);
  expect(again).not.toContain(2);
});

async function noOverflow(box: Locator, what: string) {
  const bad = await box.evaluate((el) => {
    const out: string[] = [];
    const r = el.getBoundingClientRect();
    if (r.left < -1 || r.right > innerWidth + 1) out.push(`Dialog ${r.left}…${r.right} von ${innerWidth}`);
    for (const e of el.querySelectorAll<HTMLElement>("button, label, p, li, dd, input, select")) {
      const b = e.getBoundingClientRect();
      if (b.width > 0 && (b.right > r.right + 1 || b.left < r.left - 1)) out.push(`${e.tagName} ${e.textContent?.slice(0, 40)}`);
    }
    return out;
  });
  expect(bad, what).toEqual([]);
  for (const b of await box.getByRole("button").all()) {
    await b.scrollIntoViewIfNeeded();
    await expect(b, what).toBeInViewport();
  }
}
async function accessible(page: Page, what: string) {
  const axe = await new AxeBuilder({ page }).include('[role="dialog"]').analyze();
  expect(axe.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(" ")}`), what).toEqual([]);
}

for (const [lang, theme, width] of [["de", "light", 1280], ["de", "dark", 1024], ["en", "dark", 1280], ["en", "light", 1024]] as const) {
  // spec: CLOUD-010
  // spec: CLOUD-017
  // spec: CLOUD-018
  // spec: UI-120
  // spec: UI-126
  // acceptance: independent
  test(`Dialoge lesbar und bedienbar: ${lang}, ${theme}, ${width} px`, async ({ page, rig }) => {
    await page.setViewportSize({ width, height: 640 });
    await rig.open(page, { lang, theme });
    const check = async (box: Locator, what: string) => { await noOverflow(box, what); await accessible(page, what); };
    const access = await connect(page, lang);
    await check(access, "Konto");
    await access.getByRole("button", { name: T[lang].close }).last().click();
    const start = await cloudCrawl(page, rig, lang);
    await check(start, "Startdialog");
    await start.getByRole("button", { name: T[lang].crawl }).click();
    await page.getByRole("button", { name: T[lang].action }).first().click({ timeout: 40_000 });
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByTestId("evnxt-kinds")).toBeVisible();
    await expect(dialog).toContainText("evnxt");
    await check(dialog, "Datenflussübersicht");
    await dialog.getByRole("button", { name: T[lang].agree }).click();
    await expect(dialog.getByRole("radio").first()).toBeVisible();
    await check(dialog, "Sendedialog");
    await dialog.getByRole("checkbox").first().focus();
    await page.keyboard.press("Space");
    rig.service.holdFrom = 1;
    await dialog.getByRole("button", { name: T[lang].send, exact: true }).click();
    await expect(dialog.locator("ol > li")).toHaveCount(6);
    await check(dialog, "Fortschritt");
    rig.service.release();
    await expect(dialog.getByTestId("evnxt-send-state")).toContainText(T[lang].done, { timeout: 30_000 });
    await check(dialog, "Ende");
  });
}

// spec: CLOUD-010
// spec: CLOUD-017
// spec: UI-126
// acceptance: independent
test("nur mit der Tastatur: zustimmen, bestätigen, senden; der Fokus geht nie verloren", async ({ page, rig, browserName }) => {
  // WebKit springt mit Tab nur zu Eingabefeldern, solange die Systemoption fehlt; Alt+Tab erreicht dort alles.
  const tab = browserName === "webkit" ? "Alt+Tab" : "Tab";
  await rig.open(page);
  const access = await connect(page);
  await access.getByRole("button", { name: T.de.close }).last().click();
  const start = await cloudCrawl(page, rig);
  const focusInside = () => page.evaluate(() => !!document.activeElement?.closest('[role="dialog"]'));
  /** Tabbt innerhalb des Dialogs bis zum Ziel. */
  const reach = async (target: Locator) => {
    for (let i = 0; i < 40; i++) {
      if (await target.evaluate((el) => el === document.activeElement || el.contains(document.activeElement))) return;
      await page.keyboard.press(tab);
      expect(await focusInside(), "Fokus bleibt im Dialog").toBe(true);
    }
    throw new Error("mit Tab nicht erreichbar");
  };
  await reach(start.getByRole("button", { name: T.de.crawl }));
  await page.keyboard.press("Enter");
  const offer = page.getByRole("button", { name: T.de.action }).first();
  await expect(offer).toBeVisible({ timeout: 40_000 });
  await offer.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByTestId("evnxt-kinds")).toBeVisible();
  // Escape schließt ohne Zustimmung und ohne Senden.
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect((await invoke(page, "evnxt.consentStatus") as { granted: boolean }).granted).toBe(false);

  await menu(page, "evnxt.send");
  await reach(dialog.getByRole("button", { name: T.de.agree }));
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("radio").first()).toBeVisible();
  expect(await focusInside(), "nach dem Zustimmen").toBe(true);
  await reach(dialog.getByRole("checkbox"));
  await page.keyboard.press("Space");
  await expect(dialog.getByRole("checkbox")).toBeChecked();
  await reach(dialog.getByRole("button", { name: T.de.send, exact: true }));
  await page.keyboard.press("Enter");
  await expect(dialog.getByTestId("evnxt-send-state")).toContainText(T.de.done, { timeout: 30_000 });
  expect(await focusInside(), "nach dem Senden").toBe(true);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(rig.service.done()).toHaveLength(1);
});
