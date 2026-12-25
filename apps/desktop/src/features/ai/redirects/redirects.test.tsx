// M4-R01: Ansicht „Redirect-Mapping“ (08 AI-080 bis AI-084). Fixture: MockCore mit `ai.redirects*` in der Form des Kerns
// (`crates/os-app/src/commands/ai_redirects.rs`).
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError, localError } from "../../../ipc/errors";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { allMenuContributions } from "../../../ui/menu/registry";
import { setAiPreview } from "../preview";
import { AiRedirectsHost, openAiRedirects, useAiRedirects } from "./RedirectsHost";
import { RedirectsBody } from "./RedirectsView";
import { DEFAULT_SETTINGS, type List, type Row } from "./api";

type Args = Record<string, unknown>;
let core: MockCore;
let calls: { name: string; args: Args }[];
let list: List;

const base: Row = {
  oldAddress: "https://alt.example/a", oldStatusCode: 200, oldTitle: "A", newAddress: "https://neu.example/a", newTitle: "Neu A", method: "slug",
  confidence: 0.95, similarity: null, probabilitySource: null, mappingStatus: "Mapped", alternatives: [], candidates: [], hint: null,
};
const review: Row = {
  ...base, oldAddress: "https://alt.example/b", newAddress: null, method: null, confidence: null, mappingStatus: "Review", hint: { kind: "refusal" },
  alternatives: ["https://neu.example/b"], candidates: [{ address: "https://neu.example/b", method: "embedding", similarity: 0.75 }],
};
const filled = (): List => ({
  settings: { ...DEFAULT_SETTINGS, source: { kind: "list", path: "alt.csv" } },
  notes: { computedAt: null, duplicates: 2, invalidLines: [4], urlFeaturesOnly: true, noEmbeddings: true },
  counts: { Mapped: 1, Review: 1 }, total: 2, rows: [base, review],
});
const named = (name: string) => calls.filter((c) => c.name === name).map((c) => c.args);

beforeEach(async () => {
  usePrefs.setState({ language: "de" });
  await setLanguage("de");
  core = new MockCore();
  calls = [];
  list = { settings: null, notes: null, counts: {}, total: 0, rows: [] };
  const on = (name: string, answer: (a: Args) => unknown) => core.handlers.set(name, (a: unknown) => {
    calls.push({ name, args: (a ?? {}) as Args });
    return answer((a ?? {}) as Args);
  });
  on("ai.redirectsList", () => list);
  on("ai.redirectsPlan", () => null);
  on("ai.redirectsSet", () => null);
  on("ai.redirectsCheck", () => ({ issues: [{ issue: "loop", oldAddress: "https://alt.example/x", newAddress: "https://alt.example/y" }], written: 1 }));
  on("ai.redirectsExport", (a) => ({ issues: [], written: 1, path: a.path, reportPath: a.reportPath }));
  on("ai.redirectsRun", () => {
    list = filled();
    useSession.setState({ ops: { r1: { opId: "r1", state: "done", result: { end: "Completed", requests: 0, commitErrors: [] } } as never } });
    return { opId: "r1" };
  });
  setClient(createClient(core.transport("ai-redirects")));
  useSession.setState({ ops: {} });
});
afterEach(async () => {
  cleanup();
  useSession.setState({ crawl: null, ops: {} });
  await act(async () => {
    await setAiPreview(false);
    useAiRedirects.setState({ open: false });
    usePrefs.setState({ language: "en" });
    await setLanguage("en");
  });
  setClient(null);
});

describe("Ansicht „Redirect-Mapping“", () => {
  // spec: AI-080, AI-083
  it("richtet ein Mapping ohne KI ein und zeigt danach Zeilen, Hinweise und Zahlen je Status", async () => {
    render(<RedirectsBody />);
    fireEvent.click(await screen.findByRole("button", { name: "Ohne KI zuordnen" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Wähle zuerst die Datei der alten Website.");
    expect(named("ai.redirectsPlan")).toEqual([]);
    fireEvent.click(screen.getByRole("radio", { name: "URL-Liste (TXT/CSV)" }));
    fireEvent.change(screen.getByLabelText("Datei der alten Website"), { target: { value: "alt.csv" } });
    fireEvent.change(screen.getByLabelText("Alter Host 1"), { target: { value: "alt.example" } });
    fireEvent.change(screen.getByLabelText("Neuer Host 1"), { target: { value: "neu.example" } });
    fireEvent.change(screen.getByLabelText("Annahmeschwelle (0–1)"), { target: { value: "0,9" } });
    fireEvent.click(screen.getByRole("button", { name: "Ohne KI zuordnen" }));
    await waitFor(() => expect(document.querySelectorAll("[data-ai-redirects-row]")).toHaveLength(2));
    expect(named("ai.redirectsPlan")[0]).toMatchObject({
      source: { kind: "list", path: "alt.csv" }, target: null, hostRewrites: [{ from: "alt.example", to: "neu.example" }], maxCandidates: 5, thresholds: { accept: 0.9, review: 0.5 },
    });
    expect(named("ai.redirectsRun")).toEqual([{ tasks: [], withoutAi: true }]);
    expect(screen.getByText("Zuordnung fertig. Gesendete Anfragen: 0.")).toBeTruthy();
    expect(document.querySelector("[data-ai-redirects-url-only]")).not.toBeNull();
    expect(screen.getByText("Zeilen ohne gültige Adresse: 1 (Zeile 4).")).toBeTruthy();
    expect(document.querySelector(`[data-ai-redirects-row="${review.oldAddress}"] [data-col="mapping-status"]`)!.textContent).toBe("Prüfen – das Modell hat die Antwort verweigert");
  });

  // spec: AI-081, AI-083
  it("setzt einen Kandidaten als manuelles Ziel und ändert Schwellen, beides ohne Lauf", async () => {
    list = filled();
    render(<RedirectsBody />);
    fireEvent.click(await screen.findByRole("button", { name: review.oldAddress }));
    const candidates = within(document.querySelector<HTMLElement>("[data-ai-redirects-candidates]")!);
    expect(candidates.getByText("0,7500")).toBeTruthy();
    fireEvent.click(candidates.getByRole("button"));
    await waitFor(() => expect(named("ai.redirectsSet")).toEqual([{ manual: { source: review.oldAddress, target: "https://neu.example/b" } }]));
    await screen.findByText("Gespeichert.");
    fireEvent.change(screen.getByLabelText("Prüfschwelle (0–1)"), { target: { value: "0,6" } });
    fireEvent.click(screen.getByRole("button", { name: "Schwellen anwenden" }));
    await waitFor(() => expect(named("ai.redirectsSet")[1]).toEqual({ thresholds: { accept: 0.85, review: 0.6, fallback: "none", defaultPage: null } }));
    expect(named("ai.redirectsRun")).toEqual([]);
  });

  // spec: AI-084
  it("zeigt den Prüfbericht und schreibt Datei und Bericht", async () => {
    list = filled();
    render(<RedirectsBody />);
    fireEvent.click(await screen.findByRole("button", { name: "Prüfen" }));
    expect((await screen.findByText("Schleife (nicht exportiert)")).closest("tr")!.dataset.issue).toBe("loop");
    fireEvent.click(screen.getByRole("checkbox", { name: "Ketten auflösen" }));
    expect(document.querySelector("[data-ai-redirects-issues]")).toBeNull();
    fireEvent.click(screen.getByRole("checkbox", { name: "Prüfbericht als CSV speichern" }));
    fireEvent.click(screen.getByRole("button", { name: "Exportieren…" }));
    fireEvent.change(await screen.findByLabelText("Pfad der Exportdatei"), { target: { value: "ziel.conf" } });
    fireEvent.click(screen.getByRole("button", { name: "Datei schreiben" }));
    await screen.findByText("1 Weiterleitungen gespeichert: ziel.conf");
    expect(named("ai.redirectsExport")).toEqual([{ format: "htaccess", statusCode: 301, relative: false, includeReview: false, includeFallback: false, resolveChains: true, path: "ziel.conf", reportPath: "ziel.conf.report.csv" }]);
  });

  // spec: AI-083
  it("meldet einen Fehler des Kerns in der Sprache der Oberfläche", async () => {
    list = filled();
    core.handlers.set("ai.redirectsSet", () => { throw new IpcError({ ...localError("InvalidInput", "err-ai-redirects-setting"), field: "review" }); });
    render(<RedirectsBody />);
    fireEvent.click(await screen.findByRole("button", { name: "Schwellen anwenden" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Der Wert für „Prüfschwelle (0–1)“ ist ungültig.");
  });

  // spec: AI-080
  it.each([
    ["de", "err-crawl-corrupt", "alt.ospider ist beschädigt und kann nicht gelesen werden."],
    ["de", "err-crawl-newer-version", "alt.ospider wurde mit einer neueren Version von OpenSpider gespeichert."],
    ["de", "err-crawl-migration-required", "alt.ospider ist zu alt und kann nicht gelesen werden."],
    ["de", "err-not-a-crawl-file", "alt.ospider ist keine Crawl-Datei."],
    ["en", "err-crawl-corrupt", "alt.ospider is damaged and cannot be read."],
    ["en", "err-crawl-newer-version", "alt.ospider was saved with a newer version of OpenSpider."],
    ["en", "err-crawl-migration-required", "alt.ospider is too old and cannot be read."],
    ["en", "err-not-a-crawl-file", "alt.ospider is not a crawl file."],
  ] as const)("nennt eine unlesbare Quelle verständlich (%s, %s)", async (lang, key, expected) => {
    usePrefs.setState({ language: lang });
    await setLanguage(lang);
    list = filled();
    core.handlers.set("ai.redirectsList", () => { throw new IpcError({ ...localError("Store", key, { path: "alt.ospider" }), detail: "SQLITE_ROH 11" }); });
    render(<RedirectsBody />);
    // Fluent umschließt eingesetzte Werte mit Richtungszeichen.
    const text = (await screen.findByRole("alert")).textContent!.replace(/[\u2068\u2069]/g, "");
    expect(text.startsWith(expected)).toBe(true);
    expect(text).not.toContain("SQLITE_ROH");
  });

  // spec: AI-080
  it("bietet Menüeintrag und Dialog nur mit eingeschalteter KI an", async () => {
    render(<AiRedirectsHost />);
    const items = () => allMenuContributions().flatMap((c) => c.items).filter((i) => "id" in i && i.id === "view.aiRedirects");
    expect(items()).toHaveLength(0);
    await act(async () => { await setAiPreview(true); });
    expect(items()).toHaveLength(1);
    act(() => openAiRedirects());
    expect(await screen.findByRole("dialog", { name: "Redirect-Mapping" })).toBeTruthy();
  });

  // spec: UI-120
  it("hat dieselben Schlüssel in beiden Sprachen", () => {
    const keys = (lang: string) => readFileSync(resolve(import.meta.dirname, `i18n/${lang}.ftl`), "utf8").split("\n").map((l) => l.split(" = ")[0]);
    expect(keys("de")).toEqual(keys("en"));
  });
});
