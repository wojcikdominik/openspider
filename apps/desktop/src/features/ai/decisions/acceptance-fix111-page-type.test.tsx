// acceptance: independent
// Unabhängige Abnahme Fix 1.1.1, Befund A4-17 – 08 AI-050, Nachtrag 09.12.2026 „Startseite hat Vorrang“, Kriterium 2, mit AI-031:
// „Crawl-Datei mit Antworten der Version 1.0.0, App mit Bibliotheksversion 1.1.0 → die alten Ergebnisse bleiben sichtbar, der
// Hinweis nennt `1.0.0 → 1.1.0`, ohne „Neu analysieren“ entsteht kein Request“; AI-031: „… mit Hinweis „Frage aktualisiert
// (1.0.0 → 1.1.0) – neu analysieren?“; erst „Neu analysieren“ sendet Requests.“
// Die Oberfläche liest die Systemfrage aus der mitgelieferten Bibliothek (hier nicht ersetzt, also Fassung 1.1.0); der Kern ist
// eine Attrappe, deren Spalte `AI Page Type Version` nur „1.0.0“ enthält. Ob ein Request die Maschine verlässt, prüft der
// Rust-Abnahmetest `crates/os-app/tests/acceptance_fix111_ai050_app.rs` gegen den ai-mock.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../consent/ConsentDialog", () => ({ requestConsent: vi.fn(async () => true) }));
vi.mock("../cost/EstimateDialog", () => ({ requestCostConfirmation: vi.fn(async () => true) }));

import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { setAiPreview } from "../preview";
import { DecisionsPanel } from "./DecisionsPanel";
import { DecisionsRunBar } from "./run";

const VERSION_COLUMN = "AI Page Type Version";
const HINT_DE = "Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?";

let core: MockCore;
/** Gespeicherte Versionen der Spalte `AI Page Type Version` (Attrappe des Kerns). */
let stored: string[];

const argsOf = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args as Record<string, unknown>);

function crawlStatus(): CrawlStatus {
  return {
    crawlId: "fix111-ai050", phase: "completed", mode: "spider", crawled: 3, queued: 0, discovered: 3, percent: 100, rate: 0,
    avgRate: 0, elapsedS: 1, pausedS: 0, activeThreads: 0, owner: { kind: "app", pid: 1, live: true, controllable: true },
  } as unknown as CrawlStatus;
}

beforeEach(async () => {
  vi.clearAllMocks();
  stored = ["1.0.0"];
  core = new MockCore();
  // Profil: nur die Systemfrage `page-type` aktiv (ohne Definition im Profil, AI-031 K4-63).
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "acceptance-fix111", config: { ai: { enabled: true, active_questions: ["page-type"] } } }));
  core.handlers.set("config.set", (a) => a);
  core.handlers.set("view.open", (a) => {
    const args = a as { columns: string[]; spec: { sort?: { column: string; dir: string }[] } };
    return { viewId: `v-${args.spec.sort?.[0]?.dir ?? "none"}`, version: 1, total: 3, columns: [], state: "ready" };
  });
  core.handlers.set("view.rows", (a) => {
    const args = a as { viewId: string; columns: string[] };
    const desc = args.viewId.endsWith("desc");
    const sorted = [...stored].sort();
    const value = desc ? sorted[sorted.length - 1] : sorted[0];
    return { viewId: args.viewId, version: 1, offset: 0, rowKeys: [1], columns: args.columns, cells: [args.columns.map(() => value ?? null)] };
  });
  core.handlers.set("view.close", () => null);
  core.handlers.set("ai.runStatus", () => ({ running: false, awaitingConfirmation: false, pauses: [] }));
  core.handlers.set("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 5_000_000, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  core.handlers.set("ai.decisionsRun", () => ({ opId: "op-fix111", labelKey: "op-ai-decisions", cancellable: true }));
  core.handlers.set("api.status", () => []);
  setClient(createClient(core.transport("acceptance-fix111")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "de", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setAiPreview(true);
    await setLanguage("de");
  });
  useSession.setState({ crawl: crawlStatus(), ops: {} });
});

afterEach(async () => {
  cleanup();
  useSession.setState({ crawl: null, ops: {} });
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

describe("AI-050 Nachtrag 09.12.2026, Kriterium 2: Crawl mit Antworten 1.0.0, App mit page-type 1.1.0", () => {
  // spec: AI-050 [M4]
  // spec: AI-031 [M4]
  it("zeigt den Hinweis „Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?“ und sendet ohne „Neu analysieren“ nichts", async () => {
    render(<><DecisionsRunBar /><DecisionsPanel /></>);
    expect(await screen.findByText(HINT_DE)).toBeInTheDocument();
    // Die Version stammt aus der Spalte `<Q> Version` der Frage „AI Page Type“.
    const asked = argsOf("view.open").map((a) => (a.columns as string[]).join(","));
    expect(asked).toContain(VERSION_COLUMN);
    const reanalyse = await screen.findByRole("button", { name: "Neu analysieren" });
    expect(reanalyse).toBeEnabled();
    // Ohne „Neu analysieren“ kein Lauf (auch nicht nach einer Weile).
    await new Promise((r) => setTimeout(r, 100));
    expect(argsOf("ai.decisionsRun")).toHaveLength(0);

    // „Neu analysieren“ startet einen Lauf für die aktualisierte Frage.
    fireEvent.click(reanalyse);
    await waitFor(() => expect(argsOf("ai.decisionsRun")).toHaveLength(1));
    expect(argsOf("ai.decisionsRun")[0]!.tasks).toEqual(["page-type"]);
  });

  // spec: AI-050 [M4]
  // spec: AI-031 [M4]
  it("Ergebnisse schon in 1.1.0 → kein Hinweis und kein „Neu analysieren“", async () => {
    stored = ["1.1.0"];
    render(<><DecisionsRunBar /><DecisionsPanel /></>);
    await waitFor(() => expect(argsOf("view.rows").length).toBeGreaterThanOrEqual(2));
    await new Promise((r) => setTimeout(r, 100));
    expect(screen.queryByText(/Frage aktualisiert/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Neu analysieren" })).toBeNull();
    expect(argsOf("ai.decisionsRun")).toHaveLength(0);
  });
});
