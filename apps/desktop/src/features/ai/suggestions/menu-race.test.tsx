// V01c-N3 (08 AI-070, Nachtrag K4-105): Kontextmenü „KI → Vorschläge für markierte URLs erzeugen…“ unmittelbar nach dem
// Markieren. Ein Rechtsklick auf eine noch nicht markierte Zeile markiert sie und öffnet das Menü im selben Rendern; die
// Detailauswahl veröffentlicht die Tabelle erst danach. Der Eintrag ist trotzdem aktiv, und der Dialog erhält die Markierung
// des geöffneten Menüs. Fixture: `table-advanced/fixtures/core` (UI-110), DataGrid ersetzt wie in `table-advanced.test.tsx`.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { registerTabContextEntries } from "../../../app/mainRegions";
import type { DataGridProps } from "../../../grid/DataGrid";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { view } from "../../../ipc/view";
import { useColumns } from "../../../state/columns";
import { usePrefs } from "../../../state/prefs";
import { SelectionModel } from "../../../state/selection";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { flushUiState } from "../../../state/uistate";
import { useDetailSelection } from "../../detail/frame/selection";
import { advancedFixture, advancedTabs } from "../../table-advanced/fixtures/core";
import { useSearchHistory, useSegments } from "../../table-advanced/stores";
import { UpperTable } from "../../table/UpperTable";
import { setAiPreview } from "../preview";
import { suggestContextEntries } from "./menu";
import { closeSuggestStart, useSuggestStart } from "./start";

const capture = vi.hoisted(() => ({ grid: undefined as DataGridProps | undefined }));
vi.mock("../../../grid/DataGrid", async (original) => {
  const lib = await original<typeof import("../../../grid/DataGrid")>();
  return { ...lib, DataGrid: (props: DataGridProps) => { capture.grid = props; return <div data-testid="grid" />; } };
});

const LABEL = "AI → Generate suggestions for selected URLs…";
let off: () => void = () => undefined;

beforeEach(async () => {
  const fx = advancedFixture();
  setClient(createClient(fx.core.transport()));
  useTabs.setState({ catalog: advancedTabs, order: advancedTabs.map((x) => x.id), active: "Internal", hidden: [], queries: {}, loaded: true, focusId: undefined, focusRequest: 0, error: null });
  useColumns.setState({ metadata: {}, byTab: {}, templates: [] });
  useSegments.setState({ segments: [], filter: null, error: null, revision: 0 });
  useSearchHistory.setState({ entries: [] });
  useSession.setState({ ops: {}, crawl: { crawlId: "c1", phase: "completed", owner: { kind: "app", pid: 1, live: true, controllable: true } } as CrawlStatus });
  useDetailSelection.setState({ selection: { urlIds: [] } });
  await act(async () => { await setAiPreview(true); await setLanguage("en"); });
  // Wie in den Tabs „Page Titles“, „Meta Description“ und „AI Suggestions“, hier am aktiven Tab der Fixture.
  off = registerTabContextEntries("Internal", () => suggestContextEntries());
  capture.grid = undefined;
});
afterEach(async () => {
  off();
  closeSuggestStart();
  await flushUiState();
  cleanup();
  setClient(null);
  useSession.setState({ ops: {}, crawl: null });
  usePrefs.setState({ dto: null });
});

describe("Kontextmenü unmittelbar nach dem Markieren", () => {
  // spec: AI-070 [M4]
  it("Rechtsklick auf eine unmarkierte Zeile: Eintrag aktiv, Dialog mit dieser Markierung", async () => {
    render(<UpperTable />);
    await screen.findByTestId("grid");
    await waitFor(() => expect(capture.grid?.source.total).toBe(5));
    // Markieren und Menü öffnen ohne Zwischenschritt (die Detailauswahl ist dabei noch leer).
    act(() => {
      capture.grid!.onSelectionChange(SelectionModel.empty().select(2).select(3, true));
      capture.grid!.onContextMenu({ column: "Address", urlId: 3, row: 2, x: 1, y: 1 });
    });
    const entry = await screen.findByRole("menuitem", { name: LABEL });
    expect(entry).not.toHaveAttribute("aria-disabled", "true");
    fireEvent.click(entry);
    await waitFor(() => expect(useSuggestStart.getState().open).toBe(true));
    expect(useSuggestStart.getState().preset).toEqual({ scope: "selected", urlIds: [2, 3] });
  });

  // spec: AI-070 [M4]
  // spec: UI-012
  // Die Tabelle sucht noch die Fokuszeile (langsamer Kern), während der Nutzer markiert und das Menü öffnet. Die Antwort kommt
  // vor der Wahl des Eintrags und darf die Markierung nicht auf die Fokuszeile verkleinern.
  it("Späte Antwort zur Fokuszeile: Der Dialog erhält alle markierten URLs", async () => {
    render(<UpperTable />);
    await screen.findByTestId("grid");
    await waitFor(() => expect(capture.grid?.source.total).toBe(5));
    let answer!: () => void;
    const locate = vi.spyOn(view, "locate").mockImplementationOnce(() => new Promise((resolve) => { answer = () => resolve(0); }));
    act(() => useTabs.setState({ focusId: 1, focusRequest: 1 }));
    await waitFor(() => expect(locate).toHaveBeenCalled());
    act(() => {
      capture.grid!.onSelectionChange(SelectionModel.empty().select(1).range([1, 2, 3, 4], 4));
      capture.grid!.onContextMenu({ column: "Address", urlId: 1, row: 0, x: 1, y: 1 });
    });
    const entry = await screen.findByRole("menuitem", { name: LABEL });
    await act(async () => { answer(); await new Promise((resolve) => setTimeout(resolve, 20)); });
    expect(capture.grid!.selection.value).toEqual({ kind: "ids", ids: [1, 2, 3, 4] });
    fireEvent.click(entry);
    await waitFor(() => expect(useSuggestStart.getState().open).toBe(true));
    expect(useSuggestStart.getState().preset).toEqual({ scope: "selected", urlIds: [1, 2, 3, 4] });
  });

  // spec: AI-070 [M4]
  // spec: UI-012
  it("Alles markieren: Der Dialog erhält alle Zeilen der Ansicht ohne die abgewählte, nicht nur die Fokuszeile", async () => {
    render(<UpperTable />);
    await screen.findByTestId("grid");
    await waitFor(() => expect(capture.grid?.source.total).toBe(5));
    const { viewId, version } = capture.grid!.source;
    act(() => {
      capture.grid!.onSelectionChange(SelectionModel.empty().select(1).all(viewId, version).select(3, true));
      capture.grid!.onContextMenu({ column: "Address", urlId: 2, row: 1, x: 1, y: 1 });
    });
    fireEvent.click(await screen.findByRole("menuitem", { name: LABEL }));
    await waitFor(() => expect(useSuggestStart.getState().open).toBe(true));
    expect(useSuggestStart.getState().preset).toEqual({ scope: "selected", urlIds: [1, 2, 4, 5] });
  });

  // spec: AI-070 [M4]
  // spec: AI-020 [M4]
  it("laufender Crawl: ausgegraut mit Grund, auch direkt nach dem Markieren", async () => {
    useSession.setState({ crawl: { crawlId: "c1", phase: "running", owner: { kind: "app", pid: 1, live: true, controllable: true } } as CrawlStatus });
    render(<UpperTable />);
    await screen.findByTestId("grid");
    await waitFor(() => expect(capture.grid?.source.total).toBe(5));
    act(() => capture.grid!.onContextMenu({ column: "Address", urlId: 4, row: 3, x: 1, y: 1 }));
    expect(await screen.findByRole("menuitem", { name: LABEL })).toHaveAttribute("aria-disabled", "true");
  });
});
