// Unabhängige Abnahme M4-L01 (Oberfläche): interne Linkvorschläge. Erwartungen nur aus 08 AI-090 (Hinweis ohne Embeddings,
// Standardwerte), AI-091 (Mindestpassung, Filter `Low Fit`), AI-092 (Spalten, Filter, Gruppierung, Anker hervorgehoben,
// Prüfen) und AI-093 (Höchstzahlen). Kern als MockCore; Seitentexte und Antworten sind nicht vertrauenswürdig.
// acceptance: independent
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { setAiPreview } from "../preview";
import { LinksBody } from "./LinksView";

const HOSTILE = 'Ein <img src=x onerror="alert(1)"> und <b>Zelte für Größe M</b> stehen hier.';

const row = (id: number, extra: Record<string, unknown> = {}) => ({
  id,
  sourceAddress: `http://e.test/quelle-${id}.html`,
  targetAddress: "http://e.test/ziel.html",
  anchor: "Übergröße",
  sentence: "Für Größe und Übergröße gibt es Zelte.",
  similarity: 0.8125,
  fit: 0.75,
  sourceLinkScore: 41,
  targetLinkScore: 7,
  targetUniqueInlinks: 2,
  review: "Open",
  lowFit: false,
  model: "m",
  ...extra,
});

const SETTINGS = {
  segment: null, maxLinkScore: 20, maxInlinks: 3, orphans: true, candidates: 10, minSimilarity: 0.6, maxSourceChars: 8000,
  minFit: 0.6, maxPerTarget: 5, maxPerSource: 3, segmentRule: { kind: "any" }, exclude: [],
};

let core: MockCore;
let list: Record<string, unknown>;

const answer = (rows: unknown[], extra: Record<string, unknown> = {}) => ({
  settings: SETTINGS,
  available: true,
  segments: ["Blog", "Shop"],
  counts: { all: rows.length, open: rows.length, accepted: 0, rejected: 0, lowFit: 0 },
  statuses: { Valid: rows.length },
  total: rows.length,
  rows,
  ...extra,
});

beforeEach(async () => {
  core = new MockCore();
  list = answer([row(1)]);
  core.handlers.set("ai.linksList", () => list);
  core.handlers.set("ai.linksReview", (a) => ({ changed: (a as { ids: number[] }).ids.length, overLimit: 0 }));
  core.handlers.set("ai.linksSet", () => null);
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "de", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setLanguage("de");
    await setAiPreview(true);
  });
  useSession.setState({ crawl: { crawlId: "now", phase: "completed", mode: "spider", crawled: 9, queued: 0, discovered: 9, owner: { kind: "app", pid: 1, live: true, controllable: true } } as unknown as CrawlStatus, ops: {} });
});

afterEach(() => {
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null, ops: {} });
});

const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args as Record<string, unknown>);

async function openDetail(anchor: string) {
  fireEvent.click(await screen.findByRole("button", { name: anchor }));
  return waitFor(() => {
    const quote = document.querySelector<HTMLElement>("[data-ai-links-sentence]");
    expect(quote).not.toBeNull();
    return quote!;
  });
}

describe("Interne Linkvorschläge", () => {
  // spec: AI-092
  // acceptance: independent
  it("hebt genau den Anker im Kontextsatz hervor, auch nach Umlauten", async () => {
    render(<LinksBody />);
    const quote = await openDetail("Übergröße");
    expect(quote.textContent).toBe("Für Größe und Übergröße gibt es Zelte.");
    const marks = [...quote.querySelectorAll("mark")].map((m) => m.textContent);
    expect(marks).toEqual(["Übergröße"]);
  });

  // spec: AI-092
  // acceptance: independent
  it("hebt das ganze Wort hervor, nicht den gleichen Text in einem längeren Wort davor", async () => {
    list = answer([row(1, { anchor: "Zelt", sentence: "Am Zeltplatz steht ein Zelt." })]);
    render(<LinksBody />);
    const mark = (await openDetail("Zelt")).querySelector("mark")!;
    expect(mark.previousSibling?.textContent).toBe("Am Zeltplatz steht ein ");
    expect(mark.nextSibling?.textContent).toBe(".");
  });

  // spec: AI-092
  // acceptance: independent
  it("zeigt HTML aus Seite und Antwort als Text", async () => {
    list = answer([row(1, { anchor: "<b>Zelte für Größe M</b>", sentence: HOSTILE })]);
    const { container } = render(<LinksBody />);
    const quote = await openDetail("<b>Zelte für Größe M</b>");
    expect(quote.textContent).toBe(HOSTILE);
    expect(quote.querySelector("mark")?.textContent).toBe("<b>Zelte für Größe M</b>");
    expect(container.querySelectorAll("img, b")).toHaveLength(0);
  });

  // spec: AI-092
  // acceptance: independent
  it("zeigt die Werte aller zehn Spalten je Vorschlag", async () => {
    render(<LinksBody />);
    const table = await screen.findByRole("table");
    // Zehn Spalten der Spec und die Markierung.
    expect(within(table).getAllByRole("columnheader").filter((h) => h.getAttribute("scope") === "col")).toHaveLength(11);
    const line = within(table).getByText("Für Größe und Übergröße gibt es Zelte.").closest("tr")!;
    const cells = [...line.querySelectorAll("td")].map((c) => c.textContent);
    for (const value of ["http://e.test/quelle-1.html", "http://e.test/ziel.html", "Übergröße", "0,75", "41", "7", "2", "Offen"]) {
      expect(cells).toContain(value);
    }
    expect(cells.some((c) => c?.startsWith("0,81"))).toBe(true);
  });

  // spec: AI-092
  // acceptance: independent
  it("übernimmt und lehnt den gezeigten Vorschlag ab", async () => {
    list = answer([row(1), row(2, { anchor: "Zelte" })]);
    render(<LinksBody />);
    await openDetail("Zelte");
    const detail = () => within(document.querySelector<HTMLElement>("[data-ai-links-detail]")!);
    fireEvent.click(detail().getByRole("button", { name: "Übernehmen" }));
    await waitFor(() => expect(calls("ai.linksReview")).toEqual([{ ids: [2], decision: "accept" }]));
    await waitFor(() => expect(detail().getByRole("button", { name: "Ablehnen" })).toHaveProperty("disabled", false));
    fireEvent.click(detail().getByRole("button", { name: "Ablehnen" }));
    await waitFor(() => expect(calls("ai.linksReview")[1]).toEqual({ ids: [2], decision: "reject" }));
  });

  // spec: AI-090
  // acceptance: independent
  it("bietet ohne Embeddings keinen Lauf an und nennt den Weg dorthin (de, en)", async () => {
    list = answer([], { available: false, settings: null });
    render(<LinksBody />);
    expect(await screen.findByText(/Embeddings berechnen/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Vorschläge erstellen" })).toBeNull();
    await act(async () => { await setLanguage("en"); });
    expect(await screen.findByText(/embeddings/i)).toBeTruthy();
    expect(screen.queryAllByRole("button")).toHaveLength(0);
  });

  // spec: AI-090
  // spec: AI-091
  // spec: AI-093
  // acceptance: independent
  it("beginnt mit den Standardwerten der Spec", async () => {
    list = answer([], { settings: null });
    render(<LinksBody />);
    const value = async (label: RegExp) => ((await screen.findByLabelText(label)) as HTMLInputElement).value;
    expect(await value(/^Link Score höchstens/)).toBe("20");
    expect(await value(/^Eindeutige Inlinks höchstens/)).toBe("3");
    expect(await value(/^Kandidaten je Ziel/)).toBe("10");
    expect(await value(/^Mindestähnlichkeit/)).toMatch(/^0[.,]6$/);
    expect(await value(/^Text je Quellseite/)).toBe("8000");
    expect(await value(/^Mindestpassung/)).toMatch(/^0[.,]6$/);
    expect(await value(/^Vorschläge je Ziel/)).toBe("5");
    expect(await value(/^Vorschläge je Quelle/)).toBe("3");
  });

  // spec: AI-091
  // spec: AI-093
  // acceptance: independent
  it("ändert Mindestpassung und Höchstzahlen ohne neuen Lauf", async () => {
    render(<LinksBody />);
    fireEvent.change(await screen.findByLabelText(/^Mindestpassung/), { target: { value: "0,7" } });
    fireEvent.change(screen.getByLabelText(/^Vorschläge je Quelle/), { target: { value: "2" } });
    fireEvent.click(screen.getByRole("button", { name: "Anwenden" }));
    await waitFor(() => expect(calls("ai.linksSet")).toEqual([{ minFit: 0.7, maxPerTarget: 5, maxPerSource: 2 }]));
    expect(calls("ai.linksRun")).toHaveLength(0);
  });
});
