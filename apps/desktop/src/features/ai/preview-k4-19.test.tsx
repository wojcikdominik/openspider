// K4-19 (05 UI-004, Nachtrag 01.12.2026): Schalter „KI“ ab Release 1.1 standardmäßig an, Beschriftung ohne „(Vorschau)“.
// Den Standard legt der Kern fest (`AiAppSettings`, os-model); das Frontend zeigt, was `settings.get` liefert. Fixture: MockCore
// mit den Einstellungen eines Kerns ohne gespeicherten Schalter (`aiApp.previewEnabled: true`) bzw. mit gespeichertem „aus“.
import { afterEach, describe, expect, it } from "vitest";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import type { AppSettingsDto } from "../../ipc/gen/AppSettingsDto";
import { DEFAULT_MOCK_SETTINGS, MockCore } from "../../ipc/transport/mock";
import { usePrefs } from "../../state/prefs";
import { DEFAULT_APPEARANCE } from "../../ui/tokens/theme";
import { resolvePages } from "../config/frame/registry";
import { SettingsFrame } from "../settings/frame/SettingsFrame";
import { resolveSections } from "../settings/frame/registry";
import { aiPreviewNow } from "./preview";

/** Alle Übersetzungsdateien der Oberfläche (de/en und Community-Sprachen). */
const FTL = import.meta.glob<string>(["/src/**/*.ftl"], { query: "?raw", import: "default", eager: true });

async function start(previewEnabled: boolean): Promise<MockCore> {
  const settings = { ...DEFAULT_MOCK_SETTINGS, aiApp: { previewEnabled } } as unknown as AppSettingsDto;
  const core = new MockCore(settings);
  setClient(createClient(core.transport("k4-19")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  return core;
}

afterEach(async () => {
  cleanup();
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Schalter KI (K4-19)", () => {
  // spec: UI-004 [M4]
  // Drittes Kriterium: Beschriftung de „KI“, en „AI“; „(Vorschau)“/„(Preview)“ kommt in keinem Oberflächentext mehr vor.
  it("heißt KI bzw. AI, und kein Oberflächentext enthält (Vorschau) oder (Preview)", async () => {
    const files = Object.keys(FTL);
    expect(files.length).toBeGreaterThan(10);
    const hits = files.flatMap((file) =>
      FTL[file]
        .split("\n")
        .filter((line) => !line.trimStart().startsWith("#") && /\((vorschau|preview)\)/i.test(line))
        .map((line) => `${file}: ${line}`),
    );
    expect(hits).toEqual([]);
    // SCHALTER-N1 (Entscheidung des Orchestrators 01.12.2026): kein KI-Text nennt die KI-Funktionen eine Vorschau; erlaubt bleibt
    // nur die SERP-Vorschau (Darstellung eines Suchergebnisses).
    const aiPreviewWords = files
      .filter((file) => file.startsWith("/src/features/ai/"))
      .flatMap((file) =>
        FTL[file]
          .split("\n")
          .filter((line) => !line.trimStart().startsWith("#") && /(vorschau|preview)/i.test(line.split("=").slice(1).join("=")))
          .filter((line) => !/SERP[- ](Vorschau|preview)/.test(line))
          .map((line) => `${file}: ${line}`),
      );
    expect(aiPreviewWords).toEqual([]);

    await start(true);
    await act(async () => {
      await setLanguage("de");
    });
    render(<SettingsFrame anchor="general" />);
    expect(screen.getByRole("switch", { name: "KI" })).toBeChecked();
    await act(async () => {
      await setLanguage("en");
    });
    expect(screen.getByRole("switch", { name: "AI" })).toBeChecked();
    expect(document.body.textContent).not.toMatch(/\((vorschau|preview)\)/i);
  });

  // spec: UI-004 [M4]
  // Erstes Kriterium (Oberfläche): Kern einer neuen Installation (Schalter nach Standard an) → Schalter an, Einstellungsabschnitt
  // KI und KI-Konfigurationsseite sind da, ohne dass jemand umschaltet.
  it("eine neue Installation zeigt den Schalter an und die KI-Einstellungen", async () => {
    const core = await start(true);
    expect(aiPreviewNow()).toBe(true);
    expect(resolveSections().map((s) => s.id)).toContain("ai");
    expect(resolvePages().map((p) => p.id)).toContain("ai");
    await act(async () => {
      await setLanguage("de");
    });
    render(<SettingsFrame anchor="general" />);
    const nav = screen.getByRole("tablist", { name: "Einstellungsbereiche" });
    expect(within(nav).getByRole("tab", { name: "KI" })).toBeVisible();
    expect(core.calls.filter((c) => c.cmd === "settings.set")).toEqual([]);
  });

  // spec: UI-004 [M4]
  // Zweites Kriterium (Oberfläche): gespeichertes „aus“ → Schalter aus, weder Abschnitt KI noch KI-Konfigurationsseite.
  it("ein gespeichertes aus bleibt aus", async () => {
    await start(false);
    expect(aiPreviewNow()).toBe(false);
    expect(resolveSections().map((s) => s.id)).not.toContain("ai");
    expect(resolvePages().map((p) => p.id)).not.toContain("ai");
    await act(async () => {
      await setLanguage("de");
    });
    render(<SettingsFrame anchor="general" />);
    expect(screen.getByRole("switch", { name: "KI" })).not.toBeChecked();
    const nav = screen.getByRole("tablist", { name: "Einstellungsbereiche" });
    expect(within(nav).queryByRole("tab", { name: "KI" })).toBeNull();
  });
});
