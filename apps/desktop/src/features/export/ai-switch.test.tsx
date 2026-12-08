// Befund A4-16 (05 UI-004, Nachtrag 08.12.2026): Die Menüs „Bulk-Export“ und „Berichte“ (Menüs im Fenster: ExportHost;
// Anwendungsmenü: installMainMenus / `mainMenuContributions`) und die Auswahl im Dialog „Mehrfachexport“ folgen dem Schalter
// „KI“ ohne Neustart und ohne Änderung der Crawl-Daten; maßgeblich ist der zuletzt gesetzte Stand, auch wenn eine vorher
// gestartete Ladung des Exportkatalogs später eintrifft.
// Fixture: `fixtures/a4-16-catalog.json`. Der MockCore antwortet wie der Kern nach seinem gespeicherten Schalter; der Schalter
// wird wie in der App über `setAiPreview` (`settings.set`) gestellt – eine Ladung direkt nach dem Wechsel erreicht den Kern
// dabei vor dem Speichern, wie im Produkt möglich.
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import type { AppSettingsDto } from "../../ipc/gen/AppSettingsDto";
import type { ExportCatalog } from "../../ipc/gen/ExportCatalog";
import { DEFAULT_MOCK_SETTINGS, MockCore } from "../../ipc/transport/mock";
import { usePrefs } from "../../state/prefs";
import { useSession } from "../../state/session";
import { hasAction } from "../../ui/actions";
import { mainMenuContributions } from "../../ui/menu/contributions/main";
import { allMenuContributions } from "../../ui/menu/registry";
import type { MenuContribution } from "../../ui/menu/types";
import { DEFAULT_APPEARANCE } from "../../ui/tokens/theme";
import { setAiPreview } from "../ai/preview";
import { installMainMenus } from "../help/install";
import { ExportDialog } from "./ExportDialog";
import { ExportHost } from "./ExportHost";
import { useExportContext, useExportDialog } from "./model";
import type { ExportDesktop } from "./native";
import fixture from "./fixtures/a4-16-catalog.json";

const ON = fixture.on as ExportCatalog;
const OFF = fixture.off as ExportCatalog;
const AI_NAMES = [...fixture.aiBulk, ...fixture.aiReports];
let core: MockCore;
let dispose: (() => void) | undefined;
const desktop = { choose: vi.fn(async () => null), directory: vi.fn(async () => null), reveal: vi.fn(async () => undefined) } as unknown as ExportDesktop;

const coreSwitch = () => (core.settings as unknown as { aiApp?: { previewEnabled?: boolean } }).aiApp?.previewEnabled === true;
const catalogCalls = () => core.calls.filter((c) => c.cmd === "export.catalog").length;

/** Export- und Berichtsnamen in den Menübeiträgen (`export.bulk.<name>` / `export.report.<name>`). */
function menuExports(list: readonly MenuContribution[] = allMenuContributions()): string[] {
  const out: string[] = [];
  const walk = (v: unknown) => {
    if (Array.isArray(v)) v.forEach(walk);
    else if (v && typeof v === "object") {
      const o = v as Record<string, unknown>;
      if (typeof o.action === "string" && /^export\.(bulk|report)\./.test(o.action)) out.push(o.action.replace(/^export\.(bulk|report)\./, ""));
      Object.values(o).forEach(walk);
    }
  };
  walk(list);
  return out;
}
const aiInMenus = (list?: readonly MenuContribution[]) => menuExports(list).filter((n) => AI_NAMES.includes(n));

const settle = () => act(async () => {
  for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0));
});
const toggle = (on: boolean) => act(async () => {
  await setAiPreview(on);
});

async function start(on: boolean) {
  const settings = { ...structuredClone(DEFAULT_MOCK_SETTINGS), aiApp: { previewEnabled: on } } as unknown as AppSettingsDto;
  core = new MockCore(settings);
  core.handlers.set("export.catalog", () => (coreSwitch() ? ON : OFF));
  core.handlers.set("catalog.tabs", () => (coreSwitch() ? fixture.tabsOn : fixture.tabsOff));
  core.handlers.set("export.presetList", () => []);
  core.handlers.set("mcp.status", () => ({ kind: "off" }));
  setClient(createClient(core.transport("a4-16")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "en" });
  await act(async () => {
    await setLanguage("en");
    await usePrefs.getState().load();
  });
  useExportDialog.setState({ request: null });
  useExportContext.setState({ view: null, detail: null, sidebar: null });
  useSession.setState({ ops: {}, crawl: { crawlId: "a4-16" }, countsVersion: 0 } as never);
}

beforeEach(() => {
  dispose = undefined;
});
afterEach(async () => {
  cleanup();
  dispose?.();
  await settle();
  setClient(null);
  useSession.setState({ crawl: null, ops: {} } as never);
});

describe("Menüs im Fenster (ExportHost)", () => {
  // spec: UI-004 [M4]
  it("Schalter aus ohne Datenänderung → keine KI-Einträge in „Bulk-Export“ und „Berichte“; wieder an → sie sind wieder da", async () => {
    await start(true);
    render(<ExportHost desktop={desktop} />);
    await waitFor(() => expect(aiInMenus().sort()).toEqual([...AI_NAMES].sort()));
    expect(hasAction("export.bulk.AI Decisions:All Answers")).toBe(true);
    const loads = catalogCalls();

    await toggle(false);
    await waitFor(() => expect(aiInMenus()).toEqual([]));
    expect(menuExports()).toEqual(expect.arrayContaining(["Internal:All", "Crawl Overview"]));
    // Die Einträge öffnen den Exportdialog nicht mehr.
    expect(hasAction("export.bulk.AI Decisions:All Answers")).toBe(false);
    expect(hasAction("export.report.AI:AI Crawler Access")).toBe(false);
    // Neu geladen, obwohl sich der Datenstand nicht geändert hat.
    expect(useSession.getState().countsVersion).toBe(0);
    await waitFor(() => expect(catalogCalls()).toBeGreaterThan(loads));

    await toggle(true);
    await waitFor(() => expect(aiInMenus().sort()).toEqual([...AI_NAMES].sort()));
    expect(hasAction("export.bulk.AI Decisions:All Answers")).toBe(true);
    await settle();
    expect(aiInMenus().sort()).toEqual([...AI_NAMES].sort());
    expect(useSession.getState().countsVersion).toBe(0);
  });

  // spec: UI-004 [M4]
  it("eine vor dem Ausschalten gestartete Ladung, die danach eintrifft, bringt die KI-Einträge nicht zurück", async () => {
    await start(true);
    render(<ExportHost desktop={desktop} />);
    await waitFor(() => expect(aiInMenus()).not.toEqual([]));
    let release!: (value: ExportCatalog) => void;
    const held = catalogCalls();
    core.handlers.set("export.catalog", () => new Promise<ExportCatalog>((resolve) => { release = resolve; }));
    // Neuer Datenstand: die Ladung startet mit Schalter an.
    act(() => useSession.setState({ countsVersion: 1 }));
    await waitFor(() => expect(catalogCalls()).toBe(held + 1));

    await toggle(false);
    await waitFor(() => expect(aiInMenus()).toEqual([]));
    core.handlers.set("export.catalog", () => (coreSwitch() ? ON : OFF));
    await act(async () => {
      release(ON);
    });
    await settle();
    expect(aiInMenus()).toEqual([]);
    expect(hasAction("export.bulk.AI Decisions:All Answers")).toBe(false);
    // Die verspätete Antwort wurde verworfen und der Katalog für den neuen Stand geladen.
    expect(catalogCalls()).toBeGreaterThan(held + 1);
  });

  // spec: UI-004 [M4]
  it("eine vor dem Einschalten gestartete Ladung, die danach eintrifft, entfernt die KI-Einträge nicht", async () => {
    await start(false);
    render(<ExportHost desktop={desktop} />);
    await waitFor(() => expect(menuExports()).toContain("Internal:All"));
    expect(aiInMenus()).toEqual([]);
    let release!: (value: ExportCatalog) => void;
    const held = catalogCalls();
    core.handlers.set("export.catalog", () => new Promise<ExportCatalog>((resolve) => { release = resolve; }));
    act(() => useSession.setState({ countsVersion: 1 }));
    await waitFor(() => expect(catalogCalls()).toBe(held + 1));

    await toggle(true);
    core.handlers.set("export.catalog", () => (coreSwitch() ? ON : OFF));
    await act(async () => {
      release(OFF);
    });
    await waitFor(() => expect(aiInMenus().sort()).toEqual([...AI_NAMES].sort()));
    await settle();
    expect(aiInMenus().sort()).toEqual([...AI_NAMES].sort());
  });
});

describe("Anwendungsmenü (installMainMenus)", () => {
  // spec: UI-004 [M4]
  it("folgt dem Schalter ohne Datenänderung in beiden Richtungen", async () => {
    await start(true);
    dispose = installMainMenus();
    const main = () => allMenuContributions();
    await waitFor(() => expect(aiInMenus(main()).sort()).toEqual([...AI_NAMES].sort()));
    await toggle(false);
    await waitFor(() => expect(aiInMenus(main())).toEqual([]));
    expect(menuExports(main())).toEqual(expect.arrayContaining(["Internal:All", "Crawl Overview"]));
    await toggle(true);
    // Die erste Ladung nach dem Wechsel erreicht den Kern vor dem Speichern; nach der Bestätigung wird neu geladen.
    await waitFor(() => expect(aiInMenus(main()).sort()).toEqual([...AI_NAMES].sort()));
    expect(useSession.getState().countsVersion).toBe(0);
  });

  // spec: UI-004 [M4]
  it("`mainMenuContributions` zeigt bei ausgeschaltetem Schalter auch aus einem älteren Katalog keine KI-Einträge", () => {
    const state = { recent: [], mode: "spider", mcpRunning: false, mcpAutostart: false };
    expect(aiInMenus(mainMenuContributions({ ...state, catalog: ON, aiEnabled: true })).sort()).toEqual([...AI_NAMES].sort());
    expect(aiInMenus(mainMenuContributions({ ...state, catalog: ON, aiEnabled: false }))).toEqual([]);
    expect(menuExports(mainMenuContributions({ ...state, catalog: ON, aiEnabled: false }))).toEqual(["Internal:All", "Crawl Overview"]);
  });
});

describe("Dialog „Mehrfachexport“", () => {
  // spec: UI-004 [M4]
  it("die Auswahl folgt dem Schalter auch bei geöffnetem Dialog", async () => {
    await start(true);
    render(<ExportDialog request={{ kind: "multi" }} desktop={desktop} onClose={() => undefined} onStarted={() => undefined} />);
    const aiGroups = () => screen.queryAllByRole("group", { name: /^AI/ });
    await waitFor(() => expect(aiGroups().length).toBeGreaterThan(0));
    expect(screen.getByRole("checkbox", { name: "AI Decisions:All Answers" })).toBeInTheDocument();

    await toggle(false);
    await waitFor(() => expect(aiGroups()).toEqual([]));
    expect(screen.queryByRole("checkbox", { name: "AI Decisions:All Answers" })).toBeNull();
    expect(screen.getAllByRole("group", { name: "Internal" }).length).toBeGreaterThan(0);

    await toggle(true);
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "AI Decisions:All Answers" })).toBeInTheDocument());
    expect(aiGroups().length).toBeGreaterThan(0);
  });
});
