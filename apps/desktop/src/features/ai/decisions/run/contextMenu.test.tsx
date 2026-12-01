// M4-D02b (Auflage zum owns-Zusatz 01.12.2026): Kontextmenü der oberen Tabelle mit `registerTabContextEntries` – ohne
// Registrierung und mit einer Registrierung für einen anderen Tab bleibt das Menü unverändert (Einträge und Reihenfolge);
// registrierte Einträge stehen nur am eigenen Tab und hinten. Mit Schalter „KI (Vorschau)“ aus erscheint kein KI-Eintrag.
// Fixture: `table-advanced/fixtures/core` (UI-110), DataGrid ersetzt wie in `table-advanced.test.tsx`.
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { registerTabContextEntries, tabContextEntries } from "../../../../app/mainRegions";
import type { DataGridProps } from "../../../../grid/DataGrid";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { useColumns } from "../../../../state/columns";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { useTabs } from "../../../../state/tabs";
import { flushUiState } from "../../../../state/uistate";
import { advancedFixture, advancedTabs } from "../../../table-advanced/fixtures/core";
import { useSearchHistory, useSegments } from "../../../table-advanced/stores";
import { UpperTable } from "../../../table/UpperTable";
import { DECISIONS_TAB } from "../model";
import { registerDecisionsRun } from "./index";

const capture = vi.hoisted(() => ({ grid: undefined as DataGridProps | undefined }));
vi.mock("../../../../grid/DataGrid", async (original) => {
  const lib = await original<typeof import("../../../../grid/DataGrid")>();
  return { ...lib, DataGrid: (props: DataGridProps) => { capture.grid = props; return <div data-testid="grid" />; } };
});

beforeEach(async () => {
  const fx = advancedFixture();
  setClient(createClient(fx.core.transport()));
  useTabs.setState({ catalog: advancedTabs, order: advancedTabs.map((x) => x.id), active: "Internal", hidden: [], queries: {}, loaded: true, focusId: undefined, focusRequest: 0, error: null });
  useColumns.setState({ metadata: {}, byTab: {}, templates: [] });
  useSegments.setState({ segments: [], filter: null, error: null, revision: 0 });
  useSearchHistory.setState({ entries: [] });
  useSession.setState({ ops: {} });
  capture.grid = undefined;
  await setLanguage("en");
});
afterEach(async () => { await flushUiState(); cleanup(); setClient(null); });

async function menuItems(): Promise<string[]> {
  render(<UpperTable />);
  await screen.findByTestId("grid");
  await waitFor(() => expect(capture.grid?.source.total).toBe(5));
  act(() => capture.grid!.onContextMenu({ column: "Address", urlId: 4, row: 3, x: 1, y: 1 }));
  await screen.findByRole("menuitem", { name: "Copy rows" });
  const names = screen.getAllByRole("menuitem").map((e) => e.textContent ?? "");
  cleanup();
  return names;
}

describe("registerTabContextEntries", () => {
  // spec: UI-110 [P1]
  // spec: AI-020 [M4]
  it("lässt das Menü ohne Registrierung bzw. bei Registrierung für einen anderen Tab unverändert", async () => {
    const plain = await menuItems();
    expect(plain.length).toBeGreaterThan(5);
    const off = registerTabContextEntries(DECISIONS_TAB, () => [{ id: "x", label: "Foreign entry", onAction: () => undefined }]);
    expect(await menuItems()).toEqual(plain);
    const own = registerTabContextEntries("Internal", () => [{ id: "y", label: "Own entry", onAction: () => undefined }]);
    expect(await menuItems()).toEqual([...plain, "Own entry"]);
    own();
    off();
    expect(await menuItems()).toEqual(plain);
  });

  // spec: UI-004 [M4]
  // Schalter aus: die Einträge „KI → …“ erscheinen in keinem Tab (auch registriert am aktiven Tab nicht).
  it("zeigt bei Schalter aus keinen KI-Eintrag", async () => {
    usePrefs.setState({ dto: { aiApp: { previewEnabled: false } } as never });
    const plain = await menuItems();
    const off = registerDecisionsRun();
    expect(tabContextEntries(DECISIONS_TAB)).toEqual([]);
    expect(await menuItems()).toEqual(plain);
    expect(plain.some((n) => n.startsWith("AI →"))).toBe(false);
    off();
  });
});
