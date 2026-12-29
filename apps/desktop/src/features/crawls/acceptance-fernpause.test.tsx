// Unabhängige Abnahme OUT-286/OUT-287 für die Crawl-Verwaltung: Texte und Zustände fremder Crawls, Nachladen bei Änderungen
// anderer Prozesse. Erwartungen nur aus docs/spec/06-output-ops.md.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import type { CrawlListing } from "../../ipc/gen/CrawlListing";
import type { CrawlOwner } from "../../ipc/gen/CrawlOwner";
import { useSession } from "../../state/session";
import { CrawlsHost } from "./CrawlsHost";
import { fixtureRows, managementFixture } from "./fixtures/core";
import { useCrawlsDialog } from "./model";

let fixture: ReturnType<typeof managementFixture>;
const plain = (text: string | null | undefined) => (text ?? "").replace(/[\u2066-\u2069]/g, "");
const UNREACHABLE = "Besitzerprozess nicht erreichbar – Steuerung nicht möglich";

beforeEach(async () => {
  fixture = managementFixture();
  setClient(createClient(fixture.core.transport("main")));
  localStorage.clear();
  useSession.setState({ crawl: null, ops: {} });
  await setLanguage("de");
});
afterEach(() => { vi.useRealTimers(); cleanup(); setClient(null); useCrawlsDialog.setState({ open: false }); });

/** Zeigt die Verwaltung mit einem fremden Crawl „Alpha“ und markiert ihn. */
async function foreign(phase: CrawlListing["crawl"]["phase"], owner: CrawlOwner) {
  const first = fixtureRows[0]!;
  fixture.setRows([{ ...first, locked: false, canResume: false, crawl: { ...first.crawl, phase, owner } }, ...fixtureRows.slice(1)]);
  useCrawlsDialog.setState({ open: true });
  render(<CrawlsHost desktop={fixture.desktop} />);
  const box = await screen.findByRole("checkbox", { name: "Auswählen: Alpha" });
  fireEvent.click(box);
  return box.closest("tr")!;
}
const button = (name: string) => screen.getByRole("button", { name });
/** Der Hinweis hängt an der Schaltfläche oder ihrer Hülle (deaktivierte Schaltflächen melden kein Hover). */
const hint = (name: string) => button(name).closest("[title]")?.getAttribute("title");
const controls = () => fixture.core.calls.filter(c => c.cmd === "crawls.control").map(c => c.args);

// spec: OUT-286
// acceptance: independent
it("ein wartender Crawl trägt den Zusatz mit Art und PID und bietet nur „Fortsetzen“", async () => {
  fixture.core.handlers.set("crawls.control", () => undefined);
  const row = await foreign("paused", { kind: "cli", pid: 4711, live: true, controllable: false, reachable: true, waiting: true });
  expect(plain(row.textContent)).toContain("Pausiert");
  expect(plain(row.textContent)).toContain("wartet auf Fortsetzen (cli, PID 4711)");
  expect(button("Pausieren")).toBeDisabled();
  expect(button("Fortsetzen")).toBeEnabled();
  expect(button("Löschen")).toBeDisabled();
  fireEvent.click(button("Fortsetzen"));
  await waitFor(() => expect(controls()).toEqual([{ id: fixtureRows[0]!.crawl.crawlId, request: "resume" }]));
});

// spec: OUT-286
// acceptance: independent
it("der Zusatz nennt einen MCP-Server „mcp-stdio“", async () => {
  const row = await foreign("paused", { kind: "mcp", pid: 4712, live: true, controllable: false, reachable: true, waiting: true });
  expect(plain(row.textContent)).toContain("wartet auf Fortsetzen (mcp-stdio, PID 4712)");
});

// spec: OUT-286
// acceptance: independent
it("ein laufender fremder Crawl mit erreichbarem Besitzer lässt sich pausieren", async () => {
  fixture.core.handlers.set("crawls.control", () => undefined);
  const row = await foreign("running", { kind: "mcp", pid: 4711, live: true, controllable: false, reachable: true, waiting: false });
  expect(plain(row.textContent)).not.toContain("wartet auf Fortsetzen");
  fireEvent.click(button("Pausieren"));
  await waitFor(() => expect(controls()).toEqual([{ id: fixtureRows[0]!.crawl.crawlId, request: "pause" }]));
});

// spec: OUT-286
// acceptance: independent
it("ohne erreichbaren Besitzer ist „Pausieren“ gesperrt und nennt den Grund", async () => {
  await foreign("running", { kind: "cli", pid: 4711, live: true, controllable: false, reachable: false, waiting: false });
  expect(button("Pausieren")).toBeDisabled();
  expect(hint("Pausieren")).toBe(UNREACHABLE);
  fireEvent.click(button("Pausieren"));
  expect(controls()).toEqual([]);
});

// spec: OUT-287
// acceptance: independent
it("Änderungen eines anderen Prozesses erscheinen innerhalb von 2 s (simulierte Uhr)", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: false });
  useCrawlsDialog.setState({ open: true });
  render(<CrawlsHost desktop={fixture.desktop} />);
  await act(() => vi.advanceTimersByTimeAsync(100));
  expect(screen.getByRole("checkbox", { name: "Auswählen: Alpha" })).toBeInTheDocument();
  fixture.changeOutside(rows => rows.map((r, i) => i === 0 ? { ...r, crawl: { ...r.crawl, name: "Von außen" } } : r));
  await act(() => vi.advanceTimersByTimeAsync(2_000));
  expect(screen.getByRole("checkbox", { name: "Auswählen: Von außen" })).toBeInTheDocument();
  expect(screen.queryByRole("checkbox", { name: "Auswählen: Alpha" })).toBeNull();
});
