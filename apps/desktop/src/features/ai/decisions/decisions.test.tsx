// M4-D02a: Bereich „KI-Entscheidungen“ (08 AI-037 Schwellwertfelder, AI-031 Hinweis „Frage aktualisiert“, AI-020/AI-031
// `notices` von „KI-Analyse starten“) und Detailbereich (AI-039 Verteilung als Balken). Fixture: MockCore mit
// `config.get`/`config.set` und Ansichten des Tabs „AI Decisions“ (`view.*`) in der Form des Kerns.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { setLanguage } from "../../../i18n";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { setAiPreview } from "../preview";
import { AiDecisionsDetail, bars, detailColumns } from "../../detail/ai-decisions/AiDecisionsDetail";
import { DecisionsPanel } from "./DecisionsPanel";
import { DecisionsHost } from "./host";
import {
  DECISIONS_TAB,
  activeQuestions,
  libraryQuestions,
  outdated,
  resolveThresholds,
  runNotices,
  withThresholds,
} from "./model";

type Json = Record<string, unknown>;
let core: MockCore;
let config: Json;
let stored: Record<string, string[]>;

function baseConfig(): Json {
  return { ai: { enabled: true, active_questions: ["page-type", "title-matches-content"], questions: [] } };
}

beforeEach(async () => {
  core = new MockCore();
  config = baseConfig();
  stored = { "AI Page Type Version": ["1.0.0"], "AI Title Matches Content Version": ["0.9.0", "1.0.0"] };
  core.handlers.set("config.get", () => ({ schemaVersion: 1, generator: "test", config: structuredClone(config) }));
  core.handlers.set("config.set", (args) => {
    config = (args as { config: Json }).config;
    return { invalidatedSteps: [], deferred: [] };
  });
  let views = 0;
  const open: Record<string, { columns: string[]; sort: { column: string; dir: string }[] }> = {};
  core.handlers.set("view.open", (args) => {
    const a = args as { spec: { sort: { column: string; dir: string }[] }; columns: string[] };
    const viewId = `v${++views}`;
    open[viewId] = { columns: a.columns, sort: a.spec.sort };
    return { viewId, version: 1, total: 1, columns: [], state: "ready" };
  });
  core.handlers.set("view.locate", () => 0);
  core.handlers.set("view.close", () => null);
  core.handlers.set("view.rows", (args) => {
    const a = args as { viewId: string; columns: string[] };
    const v = open[a.viewId]!;
    const sort = v.sort[0];
    if (sort) {
      const list = [...(stored[sort.column] ?? [])].sort();
      const value = sort.dir === "asc" ? list[0] : list.at(-1);
      return { viewId: a.viewId, version: 1, offset: 0, rowKeys: [1], columns: a.columns, cells: [[value ?? null]] };
    }
    const cells: Record<string, string | number | boolean | null> = {
      "AI Page Type": "product", "AI Page Type Confidence": 0.91, "AI Page Type Probabilities": '{"homepage":0.01,"category":0.05,"product":0.91}',
      "AI Page Type Status": "Success", "AI Page Type Source": "decisions-api", "AI Page Type Model": "gpt-6-luna", "AI Page Type Version": "1.0.0",
      "AI Title Matches Content": false, "AI Title Matches Content Probability": 0.08, "AI Title Matches Content Status": "Success",
      "AI Title Matches Content Source": "decisions-api", "AI Title Matches Content Model": "gpt-6-luna", "AI Title Matches Content Version": "1.0.0",
    };
    return { viewId: a.viewId, version: 1, offset: 0, rowKeys: [1], columns: a.columns, cells: [a.columns.map((c) => cells[c] ?? null)] };
  });
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setLanguage("en");
  });
});

afterEach(() => {
  cleanup();
  setClient(null);
  useSession.setState({ ops: {}, crawl: null });
});

describe("Modell", () => {
  // spec: AI-037 [M4]
  // K4-72: Profil vor Definition vor Standard (je Feld), gleiche Regel wie der Kern; Systemfrage gewinnt (K4-63).
  it("löst Schwellwerte und aktive Fragen wie der Kern auf", () => {
    expect(libraryQuestions().map((q) => q.id).sort()).toEqual([
      "content-quality", "language-matches-hreflang", "language-matches-html-lang", "meta-description-matches-content", "page-type",
      "search-intent", "soft-404", "title-matches-content", "ymyl",
    ]);
    const cfg = { ai: { enabled: true, active_questions: ["soft-404", "own"], questions: [
      { id: "soft-404", version: "9.0.0", name: "Other", type: "predicate", subject: "page" },
      { id: "own", version: "1.0.0", name: "Own", type: "score", subject: "page", thresholds: { below: 1.5 } },
    ] } };
    const qs = activeQuestions(cfg);
    expect(qs.map((q) => q.name)).toEqual(["AI Soft 404", "Own"]);
    expect(resolveThresholds({}, qs[1]!.definition)).toEqual({ trueAt: 0.5, uncertain: [0.35, 0.65], lowConfidenceBelow: 0.6, below: 1.5 });
    expect(resolveThresholds({ true_at: 0.05 }, { true_at: 0.7 }).trueAt).toBe(0.05);
    expect(activeQuestions({ ai: { ...cfg.ai, enabled: false } })).toEqual([]);
    const next = withThresholds(cfg, "soft-404", { true_at: 0.2 });
    expect((next.ai as Json).thresholds).toEqual({ "soft-404": { true_at: 0.2 } });
    expect((withThresholds(next, "soft-404", { true_at: null }).ai as Json).thresholds).toEqual({});
  });

  // spec: AI-031 [M4]
  // Hinweis bei Ergebnissen aus einer älteren Version; ohne ältere Version keiner.
  it("erkennt Ergebnisse aus einer älteren Version", () => {
    const q = libraryQuestions().find((x) => x.id === "page-type")!;
    // AI-050, Nachtrag 09.12.2026: die Bibliotheksfrage `page-type` hat Version 1.1.0 (vorher 1.0.0).
    expect(outdated(q, ["1.1.0"])).toBeNull();
    expect(outdated({ ...q, version: "1.2.0" }, ["1.1.0", "1.2.0"])).toEqual({ from: "1.1.0", to: "1.2.0" });
  });

  // spec: AI-050 [M4]
  // spec: AI-031 [M4]
  // Nachtrag 09.12.2026 (A4-17): Ergebnisse der Version 1.0.0 gegen die mitgelieferte Bibliotheksfrage 1.1.0.
  it("nennt für page-type den Wechsel 1.0.0 → 1.1.0", () => {
    const q = libraryQuestions().find((x) => x.id === "page-type")!;
    expect(q.version).toBe("1.1.0");
    expect(outdated(q, ["1.0.0"])).toEqual({ from: "1.0.0", to: "1.1.0" });
  });
});

describe("Bereich KI-Entscheidungen", () => {
  // spec: AI-037 [M4]
  // Schwellwertfelder je Frage (Schieberegler + Zahl); eine Änderung schreibt `ai.thresholds.<id>` über `config.set`
  // (auch für eine Systemfrage) und sendet keinen KI-Request.
  it("speichert den Schwellwert einer Systemfrage im Profil", async () => {
    render(<DecisionsPanel />);
    // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
    const field = await screen.findByRole("textbox", { name: "AI Title Matches Content: true from" });
    expect((field as HTMLInputElement).value).toBe("0.50");
    expect(screen.getByRole("textbox", { name: "AI Page Type: low confidence below" })).toBeTruthy();
    fireEvent.change(field, { target: { value: "0.05" } });
    fireEvent.blur(field);
    await waitFor(() => expect(((config.ai as Json).thresholds as Json)["title-matches-content"]).toEqual({ true_at: 0.05 }));
    expect(core.calls.some((c) => c.cmd.startsWith("ai.decisions"))).toBe(false);
  });

  // spec: AI-031 [M4]
  // spec: AI-020 [M4]
  // Hinweis „Frage aktualisiert (…) – neu analysieren?“; `notices` des letzten Laufs (u. a. „Profileintrag nicht verwendet“,
  // Nachtrag K4-95) in der UI-Sprache.
  it("zeigt den Versionshinweis und die Meldungen des letzten Laufs", async () => {
    useSession.setState({ ops: { "op-1": { opId: "op-1", labelKey: "op-ai-decisions", done: 1, total: 1, state: "done", error: null,
      result: { notices: [{ question: "page-type", de: "Profileintrag mit der Kennung einer Systemfrage wird nicht verwendet; es gilt die Systemfrage",
        en: "Profile entry with the id of a system question is not used; the system question applies" }] } as never } } });
    render(<DecisionsPanel />);
    expect(await screen.findByText("Question updated (0.9.0 → 1.0.0) – analyse again?")).toBeTruthy();
    expect(screen.getByText(/Profile entry with the id of a system question is not used/)).toBeTruthy();
    expect(runNotices(useSession.getState().ops, "de")[0]!.text).toMatch(/^Profileintrag/);
  });

  // spec: AI-050 [M4]
  // spec: AI-031 [M4]
  // Nachtrag 09.12.2026 (A4-17), Kriterium 2: Crawl mit Antworten von `page-type` 1.0.0, App mit Bibliotheksversion 1.1.0
  // → die alten Ergebnisse bleiben, der Hinweis nennt „1.0.0 → 1.1.0“ (de und en), ohne „Neu analysieren“ kein KI-Lauf.
  it("zeigt nach dem Update von page-type den Hinweis 1.0.0 → 1.1.0 ohne Lauf", async () => {
    stored = { "AI Page Type Version": ["1.0.0"], "AI Title Matches Content Version": ["1.0.0"] };
    render(<DecisionsPanel />);
    const hint = await screen.findByText("Question updated (1.0.0 → 1.1.0) – analyse again?");
    expect(hint.closest("[data-outdated]")!.getAttribute("data-outdated")).toBe("page-type");
    expect(document.querySelectorAll("[data-outdated]")).toHaveLength(1);
    cleanup();
    await act(async () => {
      await setLanguage("de");
    });
    render(<DecisionsPanel />);
    expect(await screen.findByText("Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?")).toBeTruthy();
    expect(core.calls.some((c) => c.cmd.startsWith("ai.decisions"))).toBe(false);
  });

  // spec: UI-004 [M4]
  // Der Bereich erscheint nur mit Schalter „KI (Vorschau)“ und aktivem Tab „AI Decisions“.
  it("erscheint nur mit Schalter und aktivem Tab", async () => {
    useTabs.setState({ active: DECISIONS_TAB });
    useSession.setState({ crawl: { crawlId: "c1" } as never });
    const { container, rerender } = render(<DecisionsHost />);
    expect(container.querySelector("aside")).toBeNull();
    await act(async () => { await setAiPreview(true); });
    rerender(<DecisionsHost />);
    expect(await screen.findByRole("complementary", { name: "AI decisions" })).toBeTruthy();
    useTabs.setState({ active: "Internal" });
    rerender(<DecisionsHost />);
    expect(container.querySelector("aside")).toBeNull();
  });
});

describe("Detailbereich", () => {
  // spec: AI-039 [M4]
  // Je Frage die Verteilung als Balken in Definitionsreihenfolge (2 Nachkommastellen), Quelle, Modell, Version.
  it("zeigt die Verteilung je Frage als Balken", async () => {
    const page = libraryQuestions().find((q) => q.id === "page-type")!;
    expect(detailColumns(page)).toContain("AI Page Type Probabilities");
    expect(bars(page, { "AI Page Type Probabilities": '{"homepage":0.01,"product":0.91}' }).map((b) => b.label)).toEqual(["homepage", "product"]);
    render(<AiDecisionsDetail selection={{ urlIds: [1], focus: 1 }} actions={{} as never} rendering={false} htmlStored={false}
      storeUncrawlable={false} positions={[]} listMode={false} />);
    const list = await screen.findByRole("list", { name: "Distribution AI Page Type" });
    expect([...list.querySelectorAll("[data-value]")].map((e) => e.getAttribute("data-value"))).toEqual(["homepage", "category", "product"]);
    expect(list.querySelector("[data-value='product'] [data-field='probability']")!.textContent).toBe("0.91");
    const title = screen.getByRole("list", { name: "Distribution AI Title Matches Content" });
    expect(title.querySelector("[data-value='true'] [data-field='probability']")!.textContent).toBe("0.08");
    expect(screen.getAllByText("gpt-6-luna").length).toBe(2);
  });
});
