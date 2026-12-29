// Fix 1.1.1, Befund A4-18: Abschlussmeldung des Exports (06 OUT-006, Nachtrag 09.12.2026). Eine Erfolgsmeldung ohne
// Warnungen schließt sich 10 s nach dem Erscheinen; die Frist ruht bei Mauszeiger oder Fokus in der Meldung und beginnt danach
// neu. Meldungen über Fehler, Abbruch, Warnungen oder übersprungene Exporte bleiben stehen, bis „Schließen“ sie entfernt.
// Simulierte Zeit (vi.useFakeTimers); Fixture `fixtures/out-basic-site.json` wie in `export.test.tsx`.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createClient, setClient } from "../../ipc/client";
import { MockCore } from "../../ipc/transport/mock";
import type { OpStatus } from "../../ipc/gen/OpStatus";
import { setLanguage } from "../../i18n";
import { usePrefs } from "../../state/prefs";
import { useSession } from "../../state/session";
import type { ExportRequest } from "./model";
import { openExport, useExportContext, useExportDialog } from "./model";
import { ExportHost, SUCCESS_DISMISS_MS } from "./ExportHost";
import type { ExportDesktop } from "./native";
import fixture from "./fixtures/out-basic-site.json";

let core: MockCore;
let desktop: ExportDesktop;
const handle = { opId: "export-1", labelKey: "export-progress", cancellable: true };
const view = fixture.view as ExportRequest;
const PATH = "/fixture/view.csv";

beforeEach(async () => {
  core = new MockCore();
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
  await usePrefs.getState().load();
  useSession.setState({ ops: {}, crawl: null, countsVersion: 0 });
  useExportDialog.setState({ request: null });
  useExportContext.setState({ view: null, detail: null, sidebar: null });
  core.handlers.set("export.view", () => handle);
  core.handlers.set("export.suggestName", () => fixture.name);
  core.handlers.set("export.catalog", () => fixture.catalog);
  core.handlers.set("catalog.tabs", () => fixture.tabs);
  core.handlers.set("export.presetList", () => [fixture.preset]);
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "fixture", config: { sitemap_gen: {} } }));
  core.handlers.set("config.set", () => ({ invalidatedSteps: [], deferred: [] }));
  desktop = { choose: vi.fn(async () => PATH), directory: vi.fn(async () => "/fixture"), reveal: vi.fn(async () => undefined) };
});
afterEach(() => { vi.useRealTimers(); cleanup(); setClient(null); vi.restoreAllMocks(); });

/** Startet einen Export über den Dialog und meldet danach den Endzustand `end` der Operation (ab hier simulierte Zeit). */
async function finish(end: Partial<OpStatus>) {
  render(<ExportHost desktop={desktop} />);
  act(() => openExport(view));
  const save = await screen.findByRole("button", { name: "Save…" });
  await waitFor(() => expect(save).toBeEnabled());
  fireEvent.click(save);
  await waitFor(() => expect(core.calls.filter(c => c.cmd === "export.view")).toHaveLength(1));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  act(() => useSession.setState({ ops: { [handle.opId]: { ...handle, done: 1, total: 1, ...end } as OpStatus } }));
}

const advance = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });
const message = () => document.querySelector<HTMLElement>(".os-export-notifications .os-banner");
const done: Partial<OpStatus> = { state: "done", result: { path: PATH, bytes: 100 } };

describe("Erfolgsmeldung schließt sich nach 10 s", () => {
  // spec: OUT-006
  it("ist 10 s nach dem Erscheinen nicht mehr vorhanden", async () => {
    await finish(done);
    expect(SUCCESS_DISMISS_MS).toBe(10_000);
    expect(screen.getByText("Export complete.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Open folder" })).toBeInTheDocument();
    advance(9_999);
    expect(message()).not.toBeNull();
    advance(1);
    expect(message()).toBeNull();
    expect(screen.queryByText("Export complete.")).not.toBeInTheDocument();
  });

  // spec: OUT-006
  it("bleibt, solange der Mauszeiger über ihr liegt, und verschwindet 10 s nach dem Verlassen", async () => {
    await finish(done);
    advance(4_000);
    fireEvent.mouseEnter(message()!);
    advance(60_000);
    expect(message()).not.toBeNull();
    fireEvent.mouseLeave(message()!);
    advance(9_999);
    expect(message()).not.toBeNull();
    advance(1);
    expect(message()).toBeNull();
  });

  // spec: OUT-006
  it("bleibt, solange der Fokus in ihr steht, und verschwindet 10 s nach dem Verlassen", async () => {
    await finish(done);
    advance(9_000);
    const open = screen.getByRole("button", { name: "Open folder" });
    act(() => open.focus());
    advance(60_000);
    expect(message()).not.toBeNull();
    // Fokuswechsel innerhalb der Meldung hält die Frist weiter an.
    act(() => screen.getByRole("button", { name: "Close" }).focus());
    advance(30_000);
    expect(message()).not.toBeNull();
    act(() => (document.activeElement as HTMLElement).blur());
    advance(9_999);
    expect(message()).not.toBeNull();
    advance(1);
    expect(message()).toBeNull();
  });
});

describe("andere Meldungen bleiben stehen", () => {
  const cases: [string, Partial<OpStatus>, string][] = [
    ["Fehler", { state: "failed", done: 0, error: { code: "Io", messageKey: "err-io", args: {}, retryable: true } }, "alert"],
    ["Abbruch", { state: "cancelled", done: 0 }, "Export cancelled."],
    ["Warnung", { state: "done", result: { files: [{ path: PATH, bytes: 100 }], warnings: ["Column X is not available."], skipped: [] } as never }, "Column X is not available."],
    ["übersprungene Exporte", { state: "done", result: { files: [{ path: PATH, bytes: 100 }], warnings: [], skipped: ["Screenshots"] } as never }, "Screenshots"],
  ];
  for (const [name, end, shown] of cases) {
    // spec: OUT-006
    it(`${name}: nach 60 s noch vorhanden, „Schließen“ entfernt sie`, async () => {
      await finish(end);
      if (shown === "alert") expect(screen.getByRole("alert")).toBeInTheDocument();
      else expect(message()).toHaveTextContent(shown);
      advance(60_000);
      expect(message()).not.toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "Close" }));
      expect(message()).toBeNull();
    });
  }
});
