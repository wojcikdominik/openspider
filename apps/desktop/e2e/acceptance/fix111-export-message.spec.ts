// acceptance: independent
// Unabhängige Abnahme Fix 1.1.1, Befund A4-18 – 06 OUT-006, Nachtrag 09.12.2026 „Abschlussmeldung des Exports“:
// (1) Text, Aktion („Ordner öffnen“) und „Schließen“ vollständig innerhalb der Meldung und des Fensters, auch bei langen
//     Dateipfaden; der Pfad wird an beliebiger Stelle umbrochen, nicht abgeschnitten (Fensterbreite 1 024 px, Pfad ≥ 120 Zeichen
//     ohne Leerzeichen). „Dasselbe gilt für jede andere Meldung dieser Bauart (Text, Aktion, „Schließen“)“ – geprüft an der
//     Fehlermeldung „Crawl öffnen“ mit „Reparatur versuchen“ und „Schließen“ (Verwaltung der Crawls).
// (2) Erfolgsmeldung ohne Warnungen schließt sich 10 s nach dem Erscheinen (simulierte Zeit); die Frist ruht bei Mauszeiger über
//     der Meldung und bei Tastaturfokus in ihr und beginnt danach neu.
// (3) Meldungen über Fehler, Abbruch, Warnung oder übersprungene Exporte sind nach 60 s (simulierte Zeit) noch da; „Schließen“
//     entfernt sie.
// Testseiten: die vorhandenen Harness-Seiten `e2e/export/index.html` (ExportHost mit Mock-Kern, Fixture `out-basic-site`) und
// `e2e/crawls/index.html` (CrawlsHost mit Mock-Kern); Zeit über `page.clock`. UI-Sprache der Harness: Englisch
// („Open folder“, „Close“, „Attempt repair“).
import { expect, test, type Locator, type Page } from "@playwright/test";
import type {} from "../export/harness";
import type {} from "../crawls/harness";

const WIDTH = 1024;
const HEIGHT = 768;
/** Zielpfad ohne Leerzeichen, deutlich länger als 120 Zeichen. */
const LONG_PATH = `/Users/fixture/Kundenprojekte/${"Sehr-langer-Ordnername-ohne-Leerzeichen_".repeat(4)}Abschluss/export_internal_all_2026-12-09.csv`;
const HANDLE = { opId: "export-fixture", labelKey: "export-progress", cancellable: true };

test.beforeAll(() => {
  expect(LONG_PATH.length).toBeGreaterThanOrEqual(120);
  expect(LONG_PATH).not.toMatch(/\s/);
});

async function openHarness(page: Page, url: string, ready: () => Promise<boolean>) {
  await page.setViewportSize({ width: WIDTH, height: HEIGHT });
  await page.clock.install({ time: new Date("2026-12-09T09:00:00Z") });
  // Eine abgewiesene Vite-Modulanfrage lässt den Modulgraphen dauerhaft scheitern: nur diesen Transportfehler wiederholen.
  let refused = false;
  const failed = (request: import("@playwright/test").Request) => {
    if (request.resourceType() === "script" && request.failure()?.errorText.includes("ERR_CONNECTION_REFUSED")) refused = true;
  };
  page.on("requestfailed", failed);
  try {
    await page.goto(url);
    await expect.poll(async () => {
      if (refused) {
        refused = false;
        await page.reload();
      }
      return ready();
    }, { timeout: 30_000 }).toBe(true);
  } finally {
    page.off("requestfailed", failed);
  }
}

/** Hält die simulierte Uhr an (Timer laufen nur noch über `runFor`). */
async function pauseClock(page: Page) {
  const now = await page.evaluate(() => Date.now());
  await page.clock.pauseAt(new Date(now + 1_000));
}

/** Startet einen Export der Tabelle mit Zielpfad `path`; danach läuft die Operation (Fortschrittsbalken). */
async function startExport(page: Page, path: string) {
  await page.getByRole("button", { name: "Export", exact: true }).first().click();
  await page.evaluate((p) => window.exportFixture.setDestination(p), path);
  await page.getByRole("button", { name: "Save…" }).click();
  await expect(page.getByRole("progressbar")).toBeVisible();
  // Mauszeiger weg von der Stelle, an der die Meldung erscheint.
  await page.mouse.move(2, 2);
}

/** Setzt den Zustand der Export-Operation im Sitzungszustand der Oberfläche (wie die Ereignisse des Kerns). */
async function setOp(page: Page, op: Record<string, unknown>) {
  await page.evaluate(async ({ handle, op }) => {
    const path = "/src/state/session.ts";
    const { useSession } = await import(/* @vite-ignore */ path);
    useSession.setState({ ops: { [handle.opId]: { ...handle, done: 1, total: 1, ...op } } });
  }, { handle: HANDLE, op });
}

const exportRegion = (page: Page) => page.getByRole("region", { name: "Export status" });
const exportMessage = (page: Page) => exportRegion(page).locator(".os-banner");

type Box = { x: number; y: number; width: number; height: number };
async function box(l: Locator): Promise<Box> {
  const b = await l.boundingBox();
  expect(b, "Element hat eine Fläche").not.toBeNull();
  return b!;
}

/** `inner` liegt vollständig in `outer` (Toleranz 0,5 px). */
function within(inner: Box, outer: Box, what: string) {
  const eps = 0.5;
  expect(inner.x, `${what}: links`).toBeGreaterThanOrEqual(outer.x - eps);
  expect(inner.y, `${what}: oben`).toBeGreaterThanOrEqual(outer.y - eps);
  expect(inner.x + inner.width, `${what}: rechts`).toBeLessThanOrEqual(outer.x + outer.width + eps);
  expect(inner.y + inner.height, `${what}: unten`).toBeLessThanOrEqual(outer.y + outer.height + eps);
}

const WINDOW: Box = { x: 0, y: 0, width: WIDTH, height: HEIGHT };

/** Prüft, dass das Element den Pfad vollständig zeigt: ganzer Text, kein Überlauf (auch nicht bei Vorfahren bis zur
 * Meldung), mehrzeilig umbrochen, innerhalb der Meldung und des Fensters. */
async function pathReadable(message: Locator, path: string) {
  const holder = message.getByText(path, { exact: false }).last();
  await expect(holder).toBeVisible();
  const facts = await holder.evaluate((el) => {
    const banner = el.closest(".os-banner")!;
    const clipped: string[] = [];
    for (let e: Element | null = el; e && e !== banner.parentElement; e = e.parentElement) {
      const h = e as HTMLElement;
      const style = getComputedStyle(h);
      if (h.scrollWidth > h.clientWidth + 1 && style.overflowX !== "visible") clipped.push(`${h.tagName}.${h.className}`);
      if (style.textOverflow === "ellipsis" && h.scrollWidth > h.clientWidth + 1) clipped.push(`${h.tagName} ellipsis`);
    }
    const range = document.createRange();
    range.selectNodeContents(el);
    const lines = new Set([...range.getClientRects()].filter((r) => r.width > 0).map((r) => Math.round(r.top)));
    return { text: (el.textContent ?? "").replace(/\s+/g, ""), clipped, lines: lines.size, overflow: el.scrollWidth - el.clientWidth };
  });
  expect(facts.text, "Pfad vollständig im Text").toContain(path);
  expect(facts.clipped, "kein abgeschnittener Bereich").toEqual([]);
  expect(facts.overflow, "kein waagrechter Überlauf").toBeLessThanOrEqual(1);
  expect(facts.lines, "Pfad umbrochen (mehrere Zeilen)").toBeGreaterThan(1);
  within(await box(holder), await box(message), "Pfad in der Meldung");
  within(await box(holder), WINDOW, "Pfad im Fenster");
}

/** Aktion und „Schließen“ (und die Meldung selbst) liegen vollständig in der Meldung und im Fenster. */
async function controlsInside(message: Locator, action: string | null) {
  const m = await box(message);
  within(m, WINDOW, "Meldung im Fenster");
  const names = action ? [action, "Close"] : ["Close"];
  for (const name of names) {
    const b = message.getByRole("button", { name, exact: true });
    await expect(b).toBeVisible();
    const bb = await box(b);
    within(bb, m, `„${name}“ in der Meldung`);
    within(bb, WINDOW, `„${name}“ im Fenster`);
    // Die Schaltfläche ist nicht gestaucht: ihr Inhalt passt in sie hinein.
    expect(await b.evaluate((el) => el.scrollWidth - el.clientWidth), `„${name}“ nicht abgeschnitten`).toBeLessThanOrEqual(1);
  }
}

test.describe("Exportmeldung (Harness ExportHost)", () => {
  test.beforeEach(async ({ page }) => {
    await openHarness(page, "/e2e/export/index.html?transport=mock", () => page.evaluate(() => !!window.exportFixture));
    await expect(page.getByRole("button", { name: "Sitemap", exact: true })).toBeVisible();
  });

  // spec: OUT-006
  // Kriterium 1: Zielpfad ≥ 120 Zeichen ohne Leerzeichen, Fensterbreite 1 024 px → „Open folder“ und „Close“ vollständig in der
  // Meldung und im Fenster, der Pfad vollständig lesbar (umbrochen).
  test("Erfolg mit langem Pfad: Aktion und Schließen in Meldung und Fenster, Pfad umbrochen", async ({ page }) => {
    await startExport(page, LONG_PATH);
    await pauseClock(page);
    await page.evaluate(() => window.exportFixture.complete());
    const message = exportMessage(page);
    await expect(message).toBeVisible();
    await expect(message).toContainText("Export complete.");
    await controlsInside(message, "Open folder");
    await pathReadable(message, LONG_PATH);
    await message.getByRole("button", { name: "Open folder", exact: true }).click();
    expect(await page.evaluate(() => window.exportFixture.reveals)).toEqual([LONG_PATH]);
  });

  // spec: OUT-006
  // Kriterium 1 für die übrigen Abschlussarten (Nachtrag: „Erfolg, Abbruch, Fehler“): Meldung mit Warnung und Datei (Aktion
  // vorhanden) sowie Fehler und Abbruch mit langem Pfad im Text bleiben innerhalb von Meldung und Fenster.
  for (const kind of ["warning", "failed", "cancelled"] as const) {
    test(`Abschlussart ${kind} mit langem Pfad: Text und Schaltflächen in Meldung und Fenster`, async ({ page }) => {
      await startExport(page, LONG_PATH);
      await pauseClock(page);
      if (kind === "warning") {
        await setOp(page, { state: "done", result: { files: [{ path: LONG_PATH, bytes: 10 }], warnings: [`Warnung zu ${LONG_PATH}`], skipped: [] } });
      } else if (kind === "failed") {
        await setOp(page, { state: "failed", result: null, error: { code: "Io", messageKey: "err-io", args: {}, detail: `Kann ${LONG_PATH} nicht schreiben`, retryable: false } });
      } else {
        await setOp(page, { state: "cancelled", result: { files: [{ path: LONG_PATH, bytes: 0 }], warnings: [], skipped: [] } });
      }
      const message = exportMessage(page);
      await expect(message).toBeVisible();
      const hasAction = (await message.getByRole("button", { name: "Open folder", exact: true }).count()) > 0;
      if (kind === "warning") expect(hasAction, "Erfolg mit Datei bietet „Open folder“").toBe(true);
      await controlsInside(message, hasAction ? "Open folder" : null);
      if ((await message.getByText(LONG_PATH, { exact: false }).count()) > 0) await pathReadable(message, LONG_PATH);
      // Die Meldung schneidet keinen Text ab.
      expect(await message.evaluate((el) => el.scrollWidth - el.clientWidth), "Meldung ohne Überlauf").toBeLessThanOrEqual(1);
    });
  }

  // spec: OUT-006
  // Kriterium 2, erster Teil: Erfolgsmeldung ohne Warnungen ist 10 s nach dem Erscheinen nicht mehr vorhanden (vorher schon).
  test("Erfolg ohne Warnungen schließt sich 10 s nach dem Erscheinen", async ({ page }) => {
    await startExport(page, "/fixture/view.csv");
    await pauseClock(page);
    await page.evaluate(() => window.exportFixture.complete());
    const message = exportMessage(page);
    await expect(message).toBeVisible();
    await page.clock.runFor(9_500);
    await expect(message, "nach 9,5 s noch da").toBeVisible();
    await page.clock.runFor(500);
    await expect(message, "nach 10 s fort").toHaveCount(0);
  });

  // spec: OUT-006
  // Kriterium 2, Mauszeiger: liegt er über der Meldung, bleibt sie; nach dem Verlassen beginnt die Frist neu (10 s).
  test("Mauszeiger über der Meldung hält sie; 10 s nach dem Verlassen ist sie fort", async ({ page }) => {
    await startExport(page, "/fixture/view.csv");
    await pauseClock(page);
    await page.evaluate(() => window.exportFixture.complete());
    const message = exportMessage(page);
    await expect(message).toBeVisible();
    await page.clock.runFor(6_000);
    const m = await box(message);
    await page.mouse.move(m.x + m.width / 2, m.y + m.height / 2);
    await page.clock.runFor(30_000);
    await expect(message, "unter dem Mauszeiger nach 36 s noch da").toBeVisible();
    await page.mouse.move(2, 2);
    // Die Frist beginnt neu: 9,5 s nach dem Verlassen noch da (die restlichen 4 s von vorher zählen nicht).
    await page.clock.runFor(9_500);
    await expect(message, "9,5 s nach dem Verlassen noch da").toBeVisible();
    await page.clock.runFor(500);
    await expect(message, "10 s nach dem Verlassen fort").toHaveCount(0);
  });

  // spec: OUT-006
  // Kriterium 2, Tastaturfokus: steht der Fokus (per Tab erreicht) in der Meldung, bleibt sie; nach dem Verlassen beginnt die
  // Frist neu (10 s).
  test("Tastaturfokus in der Meldung hält sie; 10 s nach dem Verlassen ist sie fort", async ({ page }) => {
    await startExport(page, "/fixture/view.csv");
    await pauseClock(page);
    await page.evaluate(() => window.exportFixture.complete());
    const message = exportMessage(page);
    await expect(message).toBeVisible();
    await page.clock.runFor(6_000);
    await page.getByRole("button", { name: "Sitemap", exact: true }).focus();
    await page.keyboard.press("Tab");
    await expect.poll(() => message.evaluate((el) => el.contains(document.activeElement)), { message: "Fokus per Tab in der Meldung" }).toBe(true);
    await page.clock.runFor(30_000);
    await expect(message, "mit Fokus nach 36 s noch da").toBeVisible();
    await page.keyboard.press("Shift+Tab");
    await expect.poll(() => message.evaluate((el) => el.contains(document.activeElement)), { message: "Fokus wieder außerhalb" }).toBe(false);
    await page.clock.runFor(9_500);
    await expect(message, "9,5 s nach dem Verlassen noch da").toBeVisible();
    await page.clock.runFor(500);
    await expect(message, "10 s nach dem Verlassen fort").toHaveCount(0);
  });

  // spec: OUT-006
  // Kriterium 3: Fehler, Abbruch, Warnung und übersprungene Exporte → nach 60 s noch vorhanden; „Close“ entfernt die Meldung.
  // Randfall aus dem Nachtrag: eine Erfolgsmeldung mit Warnungen bleibt stehen.
  const STAYING: Record<string, Record<string, unknown>> = {
    Fehler: { state: "failed", result: null, error: { code: "Io", messageKey: "err-io", args: {}, detail: "disk full", retryable: false } },
    Abbruch: { state: "cancelled", result: null },
    "Erfolg mit Warnung": { state: "done", result: { files: [{ path: "/fixture/view.csv", bytes: 10 }], warnings: ["Spalte gekürzt"], skipped: [] } },
    "Erfolg mit übersprungenem Export": { state: "done", result: { files: [{ path: "/fixture/view.csv", bytes: 10 }], warnings: [], skipped: ["Unknown Report"] } },
  };
  for (const [name, op] of Object.entries(STAYING)) {
    test(`${name}: nach 60 s noch vorhanden, „Close“ entfernt die Meldung`, async ({ page }) => {
      await startExport(page, "/fixture/view.csv");
      await pauseClock(page);
      await setOp(page, op);
      const message = exportMessage(page);
      await expect(message).toBeVisible();
      await page.clock.runFor(60_000);
      await expect(message, "nach 60 s noch da").toBeVisible();
      await message.getByRole("button", { name: "Close", exact: true }).click();
      await expect(message).toHaveCount(0);
    });
  }

  // spec: OUT-006
  // Gegenprobe zu Kriterium 2: ein zweiter erfolgreicher Export nach dem Schließen erscheint wieder und schließt sich wieder
  // selbst (die Frist beginnt mit dem Erscheinen jeder Meldung).
  test("zweite Erfolgsmeldung schließt sich ebenfalls 10 s nach ihrem Erscheinen", async ({ page }) => {
    await startExport(page, "/fixture/view.csv");
    await pauseClock(page);
    await page.evaluate(() => window.exportFixture.complete());
    const message = exportMessage(page);
    await expect(message).toBeVisible();
    await page.clock.runFor(10_000);
    await expect(message).toHaveCount(0);
    await setOp(page, { state: "running", done: 0, result: null });
    await startExport(page, "/fixture/second.csv");
    await page.evaluate(() => window.exportFixture.complete());
    await expect(message).toBeVisible();
    await page.clock.runFor(9_500);
    await expect(message).toBeVisible();
    await page.clock.runFor(500);
    await expect(message).toHaveCount(0);
  });
});

test.describe("andere Meldung derselben Bauart (Text, Aktion, „Schließen“): Crawl-Datei beschädigt", () => {
  test.beforeEach(async ({ page }) => {
    await openHarness(page, "/e2e/crawls/index.html", () => page.evaluate(() => !!window.crawlsFixture));
    await page.getByRole("button", { name: "Manage", exact: true }).click();
    await expect(page.getByRole("checkbox", { name: "Select: Alpha" })).toBeVisible();
  });

  // spec: OUT-006
  // „Dasselbe gilt für jede andere Meldung dieser Bauart (Text, Aktion, „Schließen“)“: Fehlermeldung mit langem Pfad, Aktion
  // „Attempt repair“ und „Close“ – alles vollständig in der Meldung und im Fenster, Pfad umbrochen; als Fehlermeldung bleibt sie
  // nach 60 s stehen, „Close“ entfernt sie.
  test("Fehlermeldung mit langem Pfad: Aktion und Schließen in Meldung und Fenster, Pfad umbrochen, bleibt stehen", async ({ page }) => {
    const path = LONG_PATH.replace(/\.csv$/, ".ospider");
    await page.evaluate((p) => { window.crawlsFixture.setPaths([p]); window.crawlsFixture.corrupt(); }, path);
    await page.getByRole("button", { name: "Open crawl…", exact: true }).click();
    const repair = page.getByRole("button", { name: "Attempt repair", exact: true });
    await expect(repair).toBeVisible();
    const message = page.locator(".os-banner").filter({ has: repair });
    await expect(message).toHaveCount(1);
    await controlsInside(message, "Attempt repair");
    await pathReadable(message, path);
    await pauseClock(page);
    await page.clock.runFor(60_000);
    await expect(message, "Fehlermeldung nach 60 s noch da").toBeVisible();
    await message.getByRole("button", { name: "Close", exact: true }).click();
    await expect(message).toHaveCount(0);
  });
});
