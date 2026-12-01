// Fixtures für E2E-A: Transport (Bridge oder Mock), Seiten öffnen, Fensterlabel.
import { test as base, expect, type Page } from "@playwright/test";
import { bridgeHomeReport, startBridge, type Bridge } from "../support/bridge";

export type TransportMode = "bridge" | "mock";

/** `OS_E2E_TRANSPORT`: bridge (Pflicht), mock (ohne Kern) oder auto (Bridge, wenn sie startet, sonst Mock). */
const REQUESTED = (process.env.OS_E2E_TRANSPORT ?? "auto") as "bridge" | "mock" | "auto";

export interface AppFixture {
  mode: TransportMode;
  /** Öffnet ein Fenster der App: `main`, `settings` oder die Harness-Szene. */
  open(page: Page, target: "main" | "settings" | { harness: string; params?: Record<string, string> }, params?: Record<string, string>): Promise<void>;
  /** Bisher gesammelte stderr-Ausgabe der Bridge dieses Tests (leer ohne Bridge); nur für Fehlerdiagnosen. */
  bridgeLog(): string;
  /** Nur für Fehlerdiagnosen: Crawl-Ordner (Größen, `-wal`/`-shm`) und Logs der Bridge dieses Tests; `null` ohne Bridge. */
  bridgeFiles(): { crawls: string; logs: string } | null;
}

interface Worker {
  bridge: Bridge | null;
  mode: TransportMode;
}

let announced = false;
async function launch(aiDefault = false): Promise<Worker> {
  let bridge: Bridge | null = null;
  let mode: TransportMode = "mock";
  if (REQUESTED !== "mock") {
    bridge = await startBridge({ aiDefault });
    if (bridge) mode = "bridge";
    else if (REQUESTED === "bridge") throw new Error("OS_E2E_TRANSPORT=bridge, aber os-app-bridge startet nicht (cargo build -p os-app --features e2e-bridge --bin os-app-bridge)");
  }
  if (!announced) {
    announced = true;
    console.log(`[e2e] Transport: ${mode}${mode === "mock" ? " (os-app-bridge nicht verfügbar)" : ""}`);
  }
  return { bridge, mode };
}

export const test = base.extend<{ app: AppFixture; freshState: boolean; aiDefault: boolean }, { workerBridge: Worker }>({
  /**
   * `test.use({ freshState: true })`: eigene Bridge mit leerem Home für jeden Test. Nötig für Specs, die persistierte
   * Einstellungen (Sprache, Theme, Akzent) ändern oder den Ausgangszustand voraussetzen; die Bridge je Worker behält
   * sonst Einstellungen früherer Tests desselben Workers.
   */
  freshState: [false, { option: true }],
  /**
   * `test.use({ aiDefault: true })`: eigene Bridge wie eine neue Installation – Schalter „KI“ nach dem Standard der Einstellung
   * (an). Ohne die Option gilt die Testumgebung: Schalter aus, sofern ein Test ihn nicht setzt (05 UI-004, Nachtrag K4-19).
   */
  aiDefault: [false, { option: true }],

  workerBridge: [
    async ({}, use) => {
      const worker = await launch();
      await use(worker);
      await worker.bridge?.stop();
    },
    { scope: "worker", auto: true },
  ],

  app: async ({ workerBridge, freshState, aiDefault }, use, testInfo) => {
    const own = freshState || aiDefault ? await launch(aiDefault) : null;
    const { bridge, mode } = own ?? workerBridge;
    testInfo.annotations.push({ type: "transport", description: mode });
    const query = (extra: Record<string, string> = {}) => {
      const p = new URLSearchParams(extra);
      if (bridge) p.set("bridge", bridge.url);
      else p.set("transport", "mock");
      return p.toString();
    };
    await use({
      mode,
      bridgeLog: () => bridge?.stderr?.() ?? "",
      bridgeFiles: () => (bridge?.home ? bridgeHomeReport(bridge.home) : null),
      async open(page, target, params) {
        if (target === "main") await page.goto(`/?${query(params)}`);
        else if (target === "settings") await page.goto(`/settings.html?${query(params)}`);
        else await page.goto(`/?${query({ harness: target.harness, ...target.params })}`);
      },
    });
    await own?.bridge?.stop();
  },
});

export { expect };

/** Hintergrundfarbe des Dokuments (für „Umschalten wirkt auf alle Fenster“). */
export async function backgroundOf(page: Page): Promise<string> {
  return page.evaluate(() => getComputedStyle(document.body).backgroundColor);
}
