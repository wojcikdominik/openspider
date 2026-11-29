// M4-N01 C10 (08 AI-076, Nachtrag 28.11.2026, K4-39): `registerTabPanel(tabId, Component)` ist der Anschluss der
// Tabellenregion für tab-eigene Bereiche; `UpperTable` zeigt den für den aktiven Tab registrierten Bereich neben der Tabelle
// in `u10-grid-host`, ohne eigene React-Wurzel. Fixture: `tableFixture` (MockCore der Tabellen-Commands), Tabelle gemockt.
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { DataGridProps } from "../../grid/DataGrid";
import { registerTabPanel } from "../../App";
import { createClient, setClient } from "../../ipc/client";
import { setLanguage } from "../../i18n";
import { useColumns } from "../../state/columns";
import { useSession } from "../../state/session";
import { useTabs } from "../../state/tabs";
import { flushUiState } from "../../state/uistate";
import { fixtureTabs, tableFixture } from "./fixtures/core";
import { UpperTable } from "./UpperTable";

vi.mock("../../grid/DataGrid", async (original) => {
  const lib = await original<typeof import("../../grid/DataGrid")>();
  return { ...lib, DataGrid: (_props: DataGridProps) => <div data-testid="grid" /> };
});

beforeEach(async () => {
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
});

// spec: AI-076 [M4]
it("zeigt den für den aktiven Tab registrierten Bereich neben der Tabelle, ohne eigene Wurzel", async () => {
  const Panel = () => <aside data-testid="tab-panel">panel</aside>;
  const bodyChildren = document.body.childElementCount;
  const unregister = registerTabPanel("Internal", Panel);
  try {
    const mounted = render(<UpperTable />);
    await screen.findByTestId("grid");
    const host = mounted.container.querySelector(".u10-grid-host")!;
    expect(host).toHaveAttribute("data-tab-panel", "Internal");
    expect(host.querySelector("[data-testid='tab-panel']")).not.toBeNull();
    // Im Baum der App, nicht in einem eigenen Element am Dokument (nur der Container von `render`).
    expect(document.body.childElementCount).toBe(bodyChildren + 1);
    // Anderer Tab: kein Bereich.
    act(() => useTabs.setState({ active: fixtureTabs.find((t) => t.id !== "Internal")!.id }));
    await waitFor(() => expect(screen.queryByTestId("tab-panel")).toBeNull());
    expect(host).not.toHaveAttribute("data-tab-panel");
    act(() => useTabs.setState({ active: "Internal" }));
    await screen.findByTestId("tab-panel");
    // Abmelden entfernt den Bereich ohne Neuaufbau der Tabelle.
    act(() => unregister());
    await waitFor(() => expect(screen.queryByTestId("tab-panel")).toBeNull());
    expect(screen.getByTestId("grid")).toBeInTheDocument();
  } finally {
    unregister();
  }
});

// spec: AI-076 [M4]
it("eine spätere Registrierung erscheint ohne Neuladen der Tabelle", async () => {
  render(<UpperTable />);
  await screen.findByTestId("grid");
  expect(screen.queryByTestId("late-panel")).toBeNull();
  let unregister = () => {};
  act(() => {
    unregister = registerTabPanel("Internal", () => <div data-testid="late-panel" />);
  });
  try {
    await screen.findByTestId("late-panel");
  } finally {
    act(() => unregister());
  }
});
