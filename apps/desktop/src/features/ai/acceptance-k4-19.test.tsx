// acceptance: independent – Schalter „KI“ ab Release 1.1 in der Oberfläche (05 UI-004, Nachtrag 01.12.2026, Klärung K4-19).
// Soll laut Spec: Beschriftung de „KI“, en „AI“; der Text „(Vorschau)“ bzw. „(Preview)“ kommt in der Oberfläche nicht mehr
// vor (ein anderes Wort wie „SERP-Vorschau“ ist kein Verstoß); mit Standard-Einstellungen (Schalter an) sind die KI-Tabs und
// die KI-Einstellungen sichtbar, mit gespeichertem „aus“ nicht.
// „Standard-Einstellungen“: der KI-Abschnitt, den `settings.get` des Kerns für einen leeren Einstellungsordner liefert –
// dieselbe Fixture prüft der Rust-Test `crates/os-app/tests/acceptance_k4_19_settings.rs` gegen den echten Kern.
// Der Mock-Kern liefert `catalog.tabs` wie der Kern: die vier KI-Tabs nur bei eingeschaltetem Schalter (der Kernweg selbst ist
// in den Rust-Tests geprüft); hier zählt, dass die Oberfläche sie dann zeigt bzw. ohne Schalter nicht zeigt.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import aiDefault from "../../../../../tests/fixtures/ai/k4-19-acceptance/ai-app-default.json";
import { makeT, setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import { DEFAULT_MOCK_SETTINGS, MockCore } from "../../ipc/transport/mock";
import type { AppSettingsDto } from "../../ipc/gen/AppSettingsDto";
import type { TabInfo } from "../../ipc/gen/TabInfo";
import { usePrefs } from "../../state/prefs";
import { useTabs } from "../../state/tabs";
import { flushUiState } from "../../state/uistate";
import { DEFAULT_APPEARANCE } from "../../ui/tokens/theme";
import { SettingsFrame } from "../settings/frame/SettingsFrame";
import { resolveSections } from "../settings/frame/registry";
import { resolvePages } from "../config/frame/registry";
import { configEntries } from "../toptabs/GroupNav";
import { useAiTabsSync } from "./tabs";

// 05 UI-004, Nachtrag K4-106: in 1.1 drei KI-Tabs (der Tab „AI“ ist ein Platzhalter und wird nicht angeboten).
const AI_TAB_IDS = ["AI Decisions", "AI Suggestions", "AI Search"];
const PLAIN_TABS = ["Internal", "External", "Response Codes", "Page Titles", "Custom Search"];

const ftl = import.meta.glob<string>("/src/**/i18n/*.ftl", { query: "?raw", import: "default", eager: true });

/** Einstellungen, wie sie der Kern bei leerem Einstellungsordner liefert (KI-Abschnitt aus der gemeinsamen Fixture). */
function defaults(): AppSettingsDto {
  return { ...structuredClone(DEFAULT_MOCK_SETTINGS), aiApp: structuredClone(aiDefault) } as unknown as AppSettingsDto;
}
function storedOff(): AppSettingsDto {
  const dto = defaults() as unknown as { aiApp: { previewEnabled: boolean } };
  dto.aiApp.previewEnabled = false;
  return dto as unknown as AppSettingsDto;
}

let core: MockCore;

async function start(settings: AppSettingsDto, lang: "de" | "en") {
  core = new MockCore(settings);
  // Wie der Kern: KI-Tabs im Katalog nur bei eingeschaltetem Schalter.
  core.handlers.set("catalog.tabs", (_args, { core: c }) => {
    const on = (c.settings as unknown as { aiApp?: { previewEnabled?: boolean } }).aiApp?.previewEnabled === true;
    const ids = on ? [...PLAIN_TABS, ...AI_TAB_IDS] : PLAIN_TABS;
    return ids.map((id, i) => ({ id, defaultOrder: i }) as unknown as TabInfo);
  });
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: lang, languageSetting: lang });
  await act(async () => {
    await setLanguage(lang);
    await usePrefs.getState().load();
  });
}

function Sync() {
  useAiTabsSync();
  return null;
}

const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0)); });

beforeEach(() => {
  useTabs.setState({ catalog: [], order: [], hidden: [], active: "Internal", queries: {}, loaded: false, error: null, view: "tabs", groupActive: {} });
});
afterEach(async () => {
  await flushUiState().catch(() => undefined);
  cleanup();
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Beschriftung des Schalters (K4-19)", () => {
  // spec: UI-004 [M4]
  // acceptance: independent
  it("lautet in de „KI“ und in en „AI“ – in den Texten und im Einstellungsfenster", async () => {
    expect(makeT("de")("ai-preview-switch")).toBe("KI");
    expect(makeT("en")("ai-preview-switch")).toBe("AI");
    for (const lang of ["de", "en"] as const) {
      await start(defaults(), lang);
      render(<SettingsFrame anchor="general" />);
      const name = lang === "de" ? "KI" : "AI";
      const sw = await screen.findByRole("switch", { name });
      expect(sw).toBeChecked();
      expect(document.body.textContent ?? "").not.toMatch(/\((Vorschau|Preview)\)/);
      cleanup();
    }
  });

  // spec: UI-004 [M4]
  // acceptance: independent
  it("„(Vorschau)“ und „(Preview)“ kommen in keinem Oberflächentext vor; andere Wörter mit „Vorschau“ bleiben erlaubt", () => {
    const files = Object.entries(ftl);
    expect(files.length).toBeGreaterThan(10);
    const hits: string[] = [];
    for (const [path, text] of files) {
      text.split("\n").forEach((line, i) => {
        if (line.trimStart().startsWith("#")) return;
        if (/\((Vorschau|Preview)\)/i.test(line)) hits.push(`${path}:${i + 1}: ${line.trim()}`);
      });
    }
    expect(hits).toEqual([]);
    // Alle Texte zum Schalter (Schlüssel `ai-preview-*`) nennen weder „Vorschau“ noch „Preview“ als Zusatz des Namens.
    for (const lang of ["de", "en"] as const) {
      const t = makeT(lang);
      expect(t("ai-preview-switch")).not.toMatch(/Vorschau|Preview/i);
      expect(t("ai-preview-note")).not.toMatch(/\((Vorschau|Preview)\)/i);
    }
  });
});

describe("Sichtbarkeit mit Standard-Einstellungen und mit „aus“ (K4-19)", () => {
  // spec: UI-004 [M4]
  // acceptance: independent
  it("Standard: Schalter an, Einstellungsabschnitt „KI“, KI-Konfigurationsseite und KI-Eintrag im Menü „Konfiguration ▾“", async () => {
    await start(defaults(), "de");
    expect(usePrefs.getState().dto?.aiApp?.previewEnabled).toBe(true);
    expect(resolveSections().map((s) => s.id)).toContain("ai");
    expect(resolvePages().map((p) => p.id)).toContain("ai");
    expect(configEntries(makeT("de"), true).map((e) => e.id)).toContain("config-ai");
    render(<SettingsFrame anchor="general" />);
    await screen.findByRole("switch", { name: "KI" });
    const navNames = screen.getAllByRole("tab").map((t) => t.textContent?.trim());
    expect(navNames).toContain("KI");
  });

  // spec: UI-004 [M4]
  // acceptance: independent
  it("gespeichertes „aus“: Schalter aus, kein Abschnitt „KI“, keine KI-Konfigurationsseite", async () => {
    await start(storedOff(), "de");
    expect(usePrefs.getState().dto?.aiApp?.previewEnabled).toBe(false);
    expect(resolveSections().map((s) => s.id)).not.toContain("ai");
    expect(resolvePages().map((p) => p.id)).not.toContain("ai");
    render(<SettingsFrame anchor="general" />);
    const sw = await screen.findByRole("switch", { name: "KI" });
    expect(sw).not.toBeChecked();
    const navNames = screen.getAllByRole("tab").map((t) => t.textContent?.trim());
    expect(navNames).not.toContain("KI");
  });

  // spec: UI-004 [M4]
  // acceptance: independent
  it("Tab-Leiste: Standard zeigt die vier KI-Tabs, „aus“ keinen", async () => {
    await start(defaults(), "en");
    render(<Sync />);
    await act(async () => { await useTabs.getState().load(); });
    await settle();
    expect(useTabs.getState().order).toEqual(expect.arrayContaining(AI_TAB_IDS));
    expect(useTabs.getState().hidden.filter((id) => AI_TAB_IDS.includes(id))).toEqual([]);
    cleanup();

    useTabs.setState({ catalog: [], order: [], hidden: [], active: "Internal", queries: {}, loaded: false, error: null, view: "tabs", groupActive: {} });
    await start(storedOff(), "en");
    render(<Sync />);
    await act(async () => { await useTabs.getState().load(); });
    await settle();
    expect(useTabs.getState().order.filter((id) => AI_TAB_IDS.includes(id))).toEqual([]);
    expect(useTabs.getState().catalog.map((t) => t.id).filter((id) => AI_TAB_IDS.includes(id))).toEqual([]);
  });

  // spec: UI-004 [M4]
  // acceptance: independent
  it("Umschalten im Einstellungsfenster speichert den Wert unter dem bisherigen internen Namen", async () => {
    await start(defaults(), "en");
    render(<SettingsFrame anchor="general" />);
    const sw = await screen.findByRole("switch", { name: "AI" });
    await act(async () => { sw.click(); });
    await waitFor(() => expect((core.settings as unknown as { aiApp: { previewEnabled: boolean } }).aiApp.previewEnabled).toBe(false));
    const set = core.calls.filter((c) => c.cmd === "settings.set").map((c) => JSON.stringify(c.args));
    expect(set.some((a) => a.includes("\"previewEnabled\":false"))).toBe(true);
  });
});
