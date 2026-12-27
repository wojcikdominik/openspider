// M4-L01: Ansicht „Interne Linkvorschläge“ (08 AI-090 bis AI-093). Fixture: MockCore mit `ai.links*` in der Form des Kerns
// (`crates/os-app/src/commands/ai_links.rs`).
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError, localError } from "../../../ipc/errors";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { allMenuContributions } from "../../../ui/menu/registry";
import { setAiPreview } from "../preview";
import { AiLinksHost, openAiLinks, useAiLinks } from "./LinksHost";
import { LinksBody } from "./LinksView";
import { DEFAULT_SETTINGS, splitAnchor, type List, type Row } from "./api";

type Args = Record<string, unknown>;
let core: MockCore;
let calls: { name: string; args: Args }[];
let list: List;

const first: Row = {
  id: 1, sourceAddress: "https://www.example.com/blog/a", targetAddress: "https://www.example.com/shop/zelt", anchor: "Zelt",
  sentence: "Wer zeltet, braucht ein Zelte-Buch und ein Zelt!", similarity: 0.9, fit: 0.8, sourceLinkScore: 70, targetLinkScore: 5, targetUniqueInlinks: 1,
  review: "Open", lowFit: false, model: "gpt-6-luna",
};
const second: Row = { ...first, id: 2, sourceAddress: "https://www.example.com/blog/b", anchor: "Bach", sentence: "Am Bach.", review: "Accepted", sourceLinkScore: null };
const third: Row = { ...first, id: 3, targetAddress: "https://www.example.com/shop/kocher" };
const empty = (): List => ({ settings: null, available: true, segments: ["Blog", "Shop"], counts: { all: 0, open: 0, accepted: 0, rejected: 0, lowFit: 0 }, statuses: {}, total: 0, rows: [] });
const filled = (): List => ({ ...empty(), settings: DEFAULT_SETTINGS, counts: { all: 3, open: 2, accepted: 1, rejected: 0, lowFit: 4 }, statuses: { Valid: 7, "No suggestion": 2 }, total: 3, rows: [first, second, third] });
const named = (name: string) => calls.filter((c) => c.name === name).map((c) => c.args);
const button = (name: string) => screen.getByRole("button", { name });

beforeEach(async () => {
  usePrefs.setState({ language: "de" });
  await setLanguage("de");
  core = new MockCore();
  calls = [];
  list = empty();
  const on = (name: string, answer: (a: Args) => unknown) => core.handlers.set(name, (a: unknown) => {
    calls.push({ name, args: (a ?? {}) as Args });
    return answer((a ?? {}) as Args);
  });
  on("ai.costBudget", () => null);
  on("ai.linksList", () => list);
  on("ai.linksPlan", () => null);
  on("ai.linksSet", () => null);
  on("ai.linksReview", () => ({ changed: 1, overLimit: 0 }));
  on("export.bulk", () => {
    useSession.setState({ ops: { x1: { opId: "x1", state: "done", result: { path: "ziel/links.csv", bytes: 1 } } as never } });
    return { opId: "x1" };
  });
  setClient(createClient(core.transport("ai-links")));
  useSession.setState({ ops: {} });
});
afterEach(async () => {
  cleanup();
  useSession.setState({ crawl: null, ops: {} });
  await act(async () => {
    await setAiPreview(false);
    useAiLinks.setState({ open: false });
    usePrefs.setState({ language: "en" });
    await setLanguage("en");
  });
  setClient(null);
});

describe("Ansicht „Interne Linkvorschläge“", () => {
  // spec: AI-090
  it("bietet ohne Embeddings keinen Lauf an und verweist auf die Berechnung", async () => {
    list = { ...empty(), available: false };
    render(<LinksBody />);
    await waitFor(() => expect(document.querySelector("[data-ai-links-no-embeddings]")).not.toBeNull());
    expect(screen.getByText(/Starte zuerst „Embeddings berechnen“/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Vorschläge erstellen" })).toBeNull();
  });

  // spec: AI-090, AI-091, AI-093
  it("prüft Zahlen vor dem Start und merkt die Einstellungen vor", async () => {
    render(<LinksBody />);
    fireEvent.change(await screen.findByLabelText("Kandidaten je Ziel (1–50)"), { target: { value: "viele" } });
    fireEvent.click(button("Vorschläge erstellen"));
    expect((await screen.findByRole("alert")).textContent).toBe("Der Wert für „Kandidaten je Ziel (1–50)“ ist ungültig.");
    expect(named("ai.linksPlan")).toEqual([]);
    fireEvent.change(screen.getByLabelText("Kandidaten je Ziel (1–50)"), { target: { value: "4" } });
    fireEvent.change(screen.getByLabelText("Mindestpassung (0–1)"), { target: { value: "0,7" } });
    fireEvent.change(screen.getByLabelText("Adressen ausschließen 1 (Regex)"), { target: { value: "/intern/" } });
    fireEvent.click(button("Vorschläge erstellen"));
    await waitFor(() => expect(named("ai.linksPlan")).toEqual([{ ...DEFAULT_SETTINGS, candidates: 4, minFit: 0.7, exclude: ["/intern/"] }]));
  });

  // spec: AI-092
  it("gruppiert die Zeilen, zeigt den Anker im Satz und entscheidet über markierte Vorschläge", async () => {
    list = filled();
    render(<LinksBody />);
    await waitFor(() => expect(document.querySelectorAll("[data-ai-links-row]")).toHaveLength(3));
    expect([...document.querySelectorAll<HTMLElement>("[data-ai-links-group]")].map((g) => g.textContent)).toEqual(["Ziel: https://www.example.com/shop/zelt", "Ziel: https://www.example.com/shop/kocher"]);
    expect(screen.getByText("Paare ohne gültigen Vorschlag: No suggestion (2).")).toBeTruthy();
    fireEvent.click(screen.getAllByRole("button", { name: "Zelt" })[0]!);
    const sentence = document.querySelector("[data-ai-links-sentence]")!;
    expect(sentence.textContent).toBe(first.sentence);
    expect(sentence.querySelector("mark")!.textContent).toBe("Zelt");
    expect(screen.getByText("Passung 0,80, Selbsteinschätzung des Modells (gpt-6-luna)")).toBeTruthy();
    fireEvent.click(button("Alle markieren"));
    const toolbar = screen.getByRole("group", { name: "Markierte Vorschläge" });
    fireEvent.click([...toolbar.querySelectorAll("button")].find((b) => b.textContent === "Übernehmen")!);
    await waitFor(() => expect(named("ai.linksReview")).toEqual([{ ids: [1, 3], decision: "accept" }]));
    await screen.findByText("Geänderte Vorschläge: 1.");
    core.handlers.set("ai.linksReview", () => ({ changed: 0, overLimit: 1 }));
    fireEvent.click([...document.querySelector("[data-ai-links-detail]")!.querySelectorAll("button")].find((b) => b.textContent === "Übernehmen")!);
    expect((await screen.findByRole("alert")).textContent).toContain("Nicht übernommen: 1");
  });

  // spec: AI-090
  it("zeigt den Fortschritt der Paarsuche und bricht sie ab", async () => {
    let fail: (e: unknown) => void = () => {};
    core.handlers.set("ai.linksPlan", () => new Promise((_, reject) => { fail = reject; }));
    core.handlers.set("op.cancel", (a) => { calls.push({ name: "op.cancel", args: a as Args }); return null; });
    render(<LinksBody />);
    fireEvent.click(await screen.findByRole("button", { name: "Vorschläge erstellen" }));
    await screen.findByText("Läuft…");
    act(() => useSession.setState({ ops: { s1: { opId: "s1", labelKey: "op-ai-links-search", done: 425, total: 1000, state: "running" } } }));
    expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("42");
    expect(screen.getByText("42 %")).toBeTruthy();
    fireEvent.click(button("Abbrechen"));
    await waitFor(() => expect(named("op.cancel")).toEqual([{ opId: "s1" }]));
    act(() => { useSession.setState({ ops: {} }); fail(new IpcError(localError("Cancelled", "err-cancelled"))); });
    expect((await screen.findByRole("alert")).textContent).toBe("Der Vorgang wurde abgebrochen.");
    expect(document.querySelector("[data-ai-links-running]")).toBeNull();
  });

  // spec: AI-091, AI-093
  it("ändert die Auswahl ohne Lauf und meldet ungültige Werte des Kerns", async () => {
    list = filled();
    render(<LinksBody />);
    fireEvent.change(await screen.findByLabelText("Vorschläge je Quelle"), { target: { value: "1" } });
    fireEvent.click(button("Anwenden"));
    await waitFor(() => expect(named("ai.linksSet")).toEqual([{ minFit: 0.6, maxPerTarget: 5, maxPerSource: 1 }]));
    core.handlers.set("ai.linksSet", () => { throw new IpcError({ ...localError("InvalidInput", "err-ai-links-setting"), field: "minFit" }); });
    await screen.findByText("Gespeichert.");
    fireEvent.click(button("Anwenden"));
    expect((await screen.findByRole("alert")).textContent).toBe("Der Wert für „Mindestpassung (0–1)“ ist ungültig.");
  });

  // spec: AI-092
  it("exportiert über den Katalogeintrag", async () => {
    list = filled();
    render(<LinksBody />);
    fireEvent.click(await screen.findByRole("button", { name: "Exportieren…" }));
    fireEvent.change(await screen.findByLabelText("Zielordner"), { target: { value: "ziel" } });
    fireEvent.click(button("Datei schreiben"));
    await screen.findByText("Gespeichert: ziel/links.csv");
    expect(named("export.bulk")).toEqual([{ name: "AI Suggestions:AI Link Suggestions", dir: "ziel", format: "csv", singleWorkbook: false }]);
  });

  // spec: AI-092
  it("steht nur mit Schalter „KI“ im Menü und öffnet den Dialog", async () => {
    render(<AiLinksHost />);
    const entries = () => allMenuContributions().flatMap((c) => c.items).filter((i) => "id" in i && i.id === "view.aiLinks");
    expect(entries()).toEqual([]);
    await act(async () => { await setAiPreview(true); });
    await waitFor(() => expect(entries()).toHaveLength(1));
    act(() => openAiLinks());
    expect(await screen.findByRole("dialog", { name: "Interne Linkvorschläge" })).toBeTruthy();
  });

  // spec: AI-092
  it("teilt den Satz nur an ganzen Wörtern und hat alle Texte in beiden Sprachen", () => {
    expect(splitAnchor("Zelte und ein Zelt.", "Zelt")).toEqual(["Zelte und ein ", "Zelt", "."]);
    expect(splitAnchor("Zelte", "Zelt")).toEqual(["Zelte", "", ""]);
    const keys = (lang: string) => readFileSync(resolve(import.meta.dirname, `i18n/${lang}.ftl`), "utf8").match(/^[\w-]+(?= =)/gm)!.sort();
    expect(keys("de")).toEqual(keys("en"));
  });
});
