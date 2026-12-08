// acceptance: independent
// Unabhängige Abnahme Befund A4-16 (zweite Nutzer-Abnahme 1.1), allein aus der Spec geschrieben:
// 05 UI-004, Nachtrag 08.12.2026 „Menüs „Bulk-Export“ und „Berichte“ folgen dem Schalter „KI““ (Festlegung und die ersten
// beiden Kriterien) im Licht des Nachtrags 29.11.2026 (KI-Tabs und Schalter: maßgeblich ist der zuletzt gesetzte Stand,
// auch wenn eine früher gestartete Ladung später eintrifft) und K4-89 (Schalter aus gilt für Exporte der App).
//
// Prüfebene: das Hauptfenster wird wie in der App über `bootWindow` gestartet (Menüs aus `installMainMenus`, Controller des
// Anwendungsmenüs), dazu der Export-Host des Fensters (`ExportHost`, wie in `App.tsx`). Geprüft wird das Menümodell, das der
// Controller anwendet (in Tauri die native Menüleiste). Der Kern ist die IPC-Attrappe `MockCore`: Der Schalter „KI“ ist die
// App-Einstellung `aiApp.previewEnabled` (`settings.get`/`settings.set`, Ereignis `settingsChanged`), und `export.catalog`
// liefert – wie der echte Kern – den Katalog der Fixture mit KI-Einträgen nur, solange der Schalter beim Aufruf an ist.
// Die Crawl-Daten (Sitzung, Zählerstand) bleiben während des Umschaltens unverändert.
import { act, cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { bootWindow, type Runtime } from "../../app/runtime";
import { setLanguage } from "../../i18n";
import type { AppSettingsDto } from "../../ipc/gen/AppSettingsDto";
import type { ExportCatalog } from "../../ipc/gen/ExportCatalog";
import { DEFAULT_MOCK_SETTINGS, MockCore } from "../../ipc/transport/mock";
import { useSession } from "../../state/session";
import type { ResolvedItem } from "../../ui/menu/types";
import { setAiPreview } from "../ai/preview";
import { ExportHost } from "./ExportHost";
import type { ExportDesktop } from "./native";
import fixture from "./fixtures/a4-16-acceptance/catalog.json";

/** Namen der KI-Tabs; Exporte und Berichte der KI tragen einen davon als ersten Namensteil (K4-89). */
const AI_PREFIXES = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];
/** Deutsche Bezeichnungen der KI-Einträge in den Menüs (Beobachtung und Kriterium A4-16). */
const AI_LABELS = ["KI", "KI-Entscheidungen", "KI-Vorschläge", "KI-Suche"];
const LATE_WAIT = { timeout: 5_000 };

const catalogFor = (aiOn: boolean): ExportCatalog => {
  const full = structuredClone(fixture) as ExportCatalog;
  if (aiOn) return full;
  const keep = (g: ExportCatalog["bulk"][number]) => !AI_PREFIXES.includes(g.key);
  return { ...full, bulk: full.bulk.filter(keep), reports: full.reports.filter(keep) };
};

let core: MockCore;
let runtime: Runtime | null = null;
/** `export.catalog`-Antworten, die der Test zurückhält (Ladung läuft noch). */
let held: (() => void)[] = [];
let holdCatalog = false;

const switchOn = () => (core.settings as unknown as { aiApp?: { previewEnabled?: boolean } }).aiApp?.previewEnabled === true;

async function openWindow(platform: "mac" | "win"): Promise<void> {
  held = [];
  holdCatalog = false;
  const base = structuredClone(DEFAULT_MOCK_SETTINGS) as unknown as Record<string, unknown>;
  core = new MockCore({
    ...base,
    general: { ...(base.general as object), language: "de" },
    aiApp: { previewEnabled: true, confirmationThreshold: 1, countTokenSample: false },
  } as unknown as AppSettingsDto);
  core.handlers.set("export.catalog", () => {
    // Der Kern stellt den Katalog beim Aufruf zusammen (Schalterstand zu diesem Zeitpunkt).
    const answer = catalogFor(switchOn());
    if (!holdCatalog) return answer;
    return new Promise((resolve) => held.push(() => resolve(answer)));
  });
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "a4-16-acceptance", config: { mode: "spider" } }));
  useSession.setState({ crawl: null, ops: {}, countsVersion: 0, analysis: null });
  runtime = bootWindow({ kind: "main", transport: core.transport("main"), platform, shortcuts: false });
  await act(async () => {
    await runtime!.ready;
    await setLanguage("de");
  });
  const desktop: ExportDesktop = { choose: vi.fn(async () => null), directory: vi.fn(async () => null), reveal: vi.fn(async () => undefined) } as unknown as ExportDesktop;
  render(<ExportHost desktop={desktop} />);
  // Geöffneter Crawl mit Daten; danach ändern sich die Crawl-Daten nicht mehr.
  act(() => {
    useSession.setState({ crawl: { crawlId: "a4-16-acceptance", phase: "done", crawled: 25, mode: "spider" } as never, countsVersion: 1 });
  });
}

afterEach(async () => {
  for (const release of held.splice(0)) release();
  cleanup();
  runtime?.dispose();
  runtime = null;
  useSession.setState({ crawl: null, ops: {}, countsVersion: 0, analysis: null });
  await act(async () => {
    await setLanguage("en");
  });
});

/** Bezeichnungen der Einträge der obersten Ebene eines Menüs (Untermenüs und Einträge) im angewendeten Menümodell. */
function topLabels(menu: "bulkExport" | "reports"): string[] {
  const items: ResolvedItem[] = runtime?.menu?.model()?.menus.find((m) => m.id === menu)?.items ?? [];
  return items.filter((i) => i.kind !== "separator").map((i) => i.label);
}
const aiIn = (labels: string[]) => labels.filter((l) => AI_LABELS.includes(l));

async function expectAiEntries(): Promise<void> {
  await waitFor(() => {
    expect(topLabels("bulkExport")).toContain("KI-Entscheidungen");
    expect(topLabels("reports")).toContain("KI");
  }, LATE_WAIT);
}

async function settle(): Promise<void> {
  // Gelegenheit für Folgeladungen und den Neuaufbau des Menüs (kein Zeitbudget, nur Abwarten).
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 1_200));
  });
}

describe("Menüs „Bulk-Export“ und „Berichte“ folgen dem Schalter „KI“ (UI-004, Nachtrag 08.12.2026)", () => {
  // spec: UI-004
  it.each(["mac", "win"] as const)("Fixture (%s): an → KI-Einträge; aus ohne Datenänderung → keine; wieder an → wieder da", async (platform) => {
    await openWindow(platform);
    await expectAiEntries();
    expect(aiIn(topLabels("bulkExport"))).toEqual(expect.arrayContaining(["KI", "KI-Entscheidungen", "KI-Vorschläge"]));
    const otherBulk = topLabels("bulkExport").filter((l) => !AI_LABELS.includes(l));
    const otherReports = topLabels("reports").filter((l) => !AI_LABELS.includes(l));
    const data = { crawl: useSession.getState().crawl, countsVersion: useSession.getState().countsVersion };

    await act(async () => {
      await setAiPreview(false);
    });
    await waitFor(() => {
      expect(aiIn(topLabels("bulkExport"))).toEqual([]);
      expect(aiIn(topLabels("reports"))).toEqual([]);
    }, LATE_WAIT);
    // Nur die KI-Einträge fallen weg; die Crawl-Daten haben sich nicht geändert.
    expect(topLabels("bulkExport")).toEqual(otherBulk);
    expect(topLabels("reports")).toEqual(otherReports);
    expect({ crawl: useSession.getState().crawl, countsVersion: useSession.getState().countsVersion }).toEqual(data);

    await act(async () => {
      await setAiPreview(true);
    });
    await expectAiEntries();
    expect(aiIn(topLabels("bulkExport"))).toEqual(expect.arrayContaining(["KI", "KI-Entscheidungen", "KI-Vorschläge"]));
  });

  // spec: UI-004
  it("eine vor dem Ausschalten gestartete Ladung des Exportkatalogs, die danach eintrifft, bringt die KI-Einträge nicht zurück", async () => {
    await openWindow("mac");
    await expectAiEntries();

    // Eine Ladung des Katalogs starten (bei eingeschaltetem Schalter) und ihre Antwort zurückhalten.
    holdCatalog = true;
    act(() => {
      useSession.setState((s) => ({ countsVersion: s.countsVersion + 1 }));
    });
    await waitFor(() => expect(held.length).toBeGreaterThan(0), LATE_WAIT);
    await settle();

    // Ausschalten; neue Ladungen antworten sofort (ohne KI-Einträge).
    holdCatalog = false;
    await act(async () => {
      await setAiPreview(false);
    });
    expect(switchOn()).toBe(false);

    // Die früher gestartete Ladung trifft jetzt ein – mit den KI-Einträgen vom Zeitpunkt ihres Starts.
    await act(async () => {
      for (const release of held.splice(0)) release();
      await Promise.resolve();
    });
    await settle();
    expect(aiIn(topLabels("bulkExport"))).toEqual([]);
    expect(aiIn(topLabels("reports"))).toEqual([]);
    await settle();
    expect(aiIn(topLabels("bulkExport"))).toEqual([]);
    expect(aiIn(topLabels("reports"))).toEqual([]);
  });
});
