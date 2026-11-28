// M4-N01 C17: `UpperTable` meldet eine unveränderte Tabellenauswahl nicht erneut an den Detailbereich. Eine direkt
// gesetzte Detailauswahl (z. B. aus einem Tab-Bereich) bleibt, bis sich die Tabellenauswahl tatsächlich ändert.
// Fixture: `tableFixture` (MockCore der Tabellen-Commands), Tabelle gemockt; die Auswahl kommt über `onSelectionChange`.
import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { DataGridProps } from "../../grid/DataGrid";
import { createClient, setClient } from "../../ipc/client";
import { setLanguage } from "../../i18n";
import { useColumns } from "../../state/columns";
import { SelectionModel } from "../../state/selection";
import { useSession } from "../../state/session";
import { useTabs } from "../../state/tabs";
import { flushUiState } from "../../state/uistate";
import { setDetailSelection, useDetailSelection } from "../detail/frame/selection";
import { fixtureTabs, tableFixture } from "./fixtures/core";
import { UpperTable } from "./UpperTable";

const grid: { props?: DataGridProps } = {};
vi.mock("../../grid/DataGrid", async (original) => {
  const lib = await original<typeof import("../../grid/DataGrid")>();
  return { ...lib, DataGrid: (props: DataGridProps) => { grid.props = props; return <div data-testid="grid" />; } };
});

beforeEach(async () => {
  grid.props = undefined;
  setClient(createClient(tableFixture().core.transport()));
  useTabs.setState({ catalog: fixtureTabs, order: fixtureTabs.map((t) => t.id), active: "Internal", hidden: [], queries: {}, loaded: true, focusId: undefined, focusRequest: 0, error: null });
  useColumns.setState({ metadata: {}, byTab: {} });
  useSession.setState({ ops: {} });
  await setLanguage("en");
});
afterEach(async () => {
  await flushUiState();
  cleanup();
  setClient(null);
  setDetailSelection({ urlIds: [] });
});

const detailIds = () => useDetailSelection.getState().selection.urlIds;

// spec: UI-030
// spec: AI-076 [M4]
it("meldet eine unveränderte Tabellenauswahl nicht erneut und lässt eine direkt gesetzte Detailauswahl stehen", async () => {
  render(<UpperTable />);
  await screen.findByTestId("grid");
  act(() => grid.props!.onSelectionChange(SelectionModel.empty().select(1)));
  expect(detailIds()).toEqual([1]);

  // Direkt gesetzte Detailauswahl (z. B. Prüfbereich eines Tabs).
  act(() => setDetailSelection({ urlIds: [3], focus: 3, topTab: "Internal" }));
  // Neues, aber gleiches Auswahlobjekt der Tabelle: keine erneute Meldung.
  act(() => grid.props!.onSelectionChange(SelectionModel.empty().select(1)));
  expect(detailIds()).toEqual([3]);
  act(() => grid.props!.onSelectionChange(SelectionModel.empty()));
  expect(detailIds()).toEqual([]);
  act(() => setDetailSelection({ urlIds: [3], focus: 3, topTab: "Internal" }));
  act(() => grid.props!.onSelectionChange(SelectionModel.empty()));
  expect(detailIds()).toEqual([3]);

  // Eine geänderte Tabellenauswahl wird gemeldet.
  act(() => grid.props!.onSelectionChange(SelectionModel.empty().select(2)));
  expect(detailIds()).toEqual([2]);
});
