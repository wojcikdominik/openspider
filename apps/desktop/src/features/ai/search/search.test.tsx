// M4-S02: Bereich „KI-Suche“ – Auswahl der Tokens (08 AI-121, Standard: alle nicht veralteten), Report „AI Crawler Access“,
// Bereich „llms.txt“ mit Detailansicht und Zeilennummern (AI-123), Leerzustände (UI-016), Schalter „KI (Vorschau)“ und i18n
// de/en. Fixture: MockCore mit Antworten in der Form von `ai.searchRun` (Ergebnis über den Tick der Operation).
import { readFileSync } from "node:fs";
import { join } from "node:path";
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
import type { SearchResults } from "./api";
import { AiSearchPanel } from "./AiSearchPanel";
import { AiSearchHost, SEARCH_TAB } from "./host";

const H = "http://ai-mixed.test:8080";

function results(withData: boolean): SearchResults {
  return {
    catalog: [
      { token: "GPTBot", operator: "OpenAI", category: "training", deprecated: false, replacedBy: null, defaultSelected: true },
      { token: "OAI-SearchBot", operator: "OpenAI", category: "search", deprecated: false, replacedBy: null, defaultSelected: true },
      { token: "Google-Extended", operator: "Google", category: "control-token", deprecated: false, replacedBy: null, defaultSelected: true },
      { token: "anthropic-ai", operator: "Anthropic", category: "training", deprecated: true, replacedBy: "ClaudeBot", defaultSelected: false },
    ],
    access: withData ? {
      evaluatedAt: "2026-11-29T10:00:00.000Z",
      defaultSelection: true,
      tokens: ["GPTBot", "OAI-SearchBot", "Google-Extended"],
      unreachablePolicy: "block_host",
      rows: [
        { host: H, token: "GPTBot", operator: "OpenAI", category: "training", matchedGroup: "GPTBot", homepageAllowed: false, blockedUrls: 3, totalUrls: 3, blockedPct: "100.00", access: "Blocked", matchedRule: "Disallow: /", matchedRuleLine: 2, note: "", noteKind: "" },
        { host: H, token: "OAI-SearchBot", operator: "OpenAI", category: "search", matchedGroup: "*", homepageAllowed: true, blockedUrls: 0, totalUrls: 3, blockedPct: "0.00", access: "Allowed", matchedRule: "", matchedRuleLine: null, note: "", noteKind: "" },
        { host: H, token: "Google-Extended", operator: "Google", category: "control-token", matchedGroup: "*", homepageAllowed: true, blockedUrls: 0, totalUrls: 3, blockedPct: "0.00", access: "Allowed", matchedRule: "", matchedRuleLine: null, note: "x", noteKind: "control-token" },
      ],
    } : null,
    llms: withData ? {
      checkedAt: "2026-11-29T10:01:00.000Z",
      options: { crawlLinks: true, sizeWarningBytes: 10 * 1024 * 1024 },
      files: [
        { host: H, file: "llms.txt", url: `${H}/llms.txt`, state: "checked", statusCode: 200, contentType: "text/plain", size: 120, readBytes: 120, encoding: "UTF-8", valid: false, errors: 1, warnings: 0, sections: 3, links: 6, brokenLinks: 1, nonIndexableLinks: 1, externalLinks: 1,
          findings: [{ code: "heading_level", severity: "error", line: 7, detail: "### Tief" }],
          linkChecks: [{ line: 9, title: "Fehlt", href: "/fehlt.html", url: `${H}/fehlt.html`, optional: false, internal: true, source: "fetched", statusCode: 404, indexable: false }] },
        { host: H, file: "llms-full.txt", url: `${H}/llms-full.txt`, state: "missing", statusCode: 404, contentType: "", size: null, readBytes: 0, encoding: "", valid: null, errors: 0, warnings: 0, sections: 0, links: 0, brokenLinks: 0, nonIndexableLinks: 0, externalLinks: 0, findings: [], linkChecks: [] },
      ],
    } : null,
  };
}

let core: MockCore;
let stored: SearchResults;
let op = 0;

beforeEach(async () => {
  core = new MockCore();
  stored = results(false);
  core.handlers.set("ai.searchRun", (args) => {
    const a = args as { tasks: string[] };
    if (!a.tasks.includes("results")) stored = results(true);
    const opId = `op-${++op}`;
    const snapshot = structuredClone(stored);
    queueMicrotask(() => useSession.setState((s) => ({ ops: { ...s.ops, [opId]: { opId, labelKey: "op-ai-search", done: 1, total: 1, state: "done", result: snapshot as never, error: null } } })));
    return { opId };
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
  useSession.setState({ ops: {} });
});

const calls = () => core.calls.filter((c) => c.cmd === "ai.searchRun").map((c) => c.args as Record<string, unknown>);

describe("KI-Suche", () => {
  // spec: AI-121 [M4]
  // Auswahl der Tokens: Standard = alle nicht veralteten; eine eigene Auswahl geht als `tokens` an den Kern.
  it("wählt standardmäßig alle nicht veralteten Tokens und sendet eine eigene Auswahl", async () => {
    render(<AiSearchPanel />);
    const gpt = await screen.findByRole("checkbox", { name: "GPTBot" });
    expect(gpt).toBeChecked();
    expect(screen.getByRole("checkbox", { name: /anthropic-ai/ })).not.toBeChecked();
    expect(screen.getByText("No evaluation yet. The crawl analysis evaluates access in its “AI Search” step; “Evaluate access” evaluates now with the selected tokens.")).toBeTruthy();
    expect(document.querySelectorAll("[data-empty-state='NO_DATA_YET']").length).toBe(2);
    fireEvent.click(screen.getByRole("button", { name: "Evaluate access" }));
    await waitFor(() => expect(calls().at(-1)).toMatchObject({ tasks: ["robots"], tokens: null }));
    expect(await screen.findByText("Line 2: Disallow: /")).toBeTruthy();
    expect(screen.getByText("Blocked")).toBeTruthy();
    expect(screen.getByText("Control token: governs how the content may be used, not crawling.")).toBeTruthy();
    fireEvent.click(screen.getByRole("checkbox", { name: "OAI-SearchBot" }));
    fireEvent.click(screen.getByRole("checkbox", { name: /anthropic-ai/ }));
    fireEvent.click(screen.getByRole("button", { name: "Evaluate access" }));
    await waitFor(() => expect(calls().at(-1)).toMatchObject({ tasks: ["robots"], tokens: ["GPTBot", "Google-Extended", "anthropic-ai"] }));
    fireEvent.click(screen.getByRole("button", { name: "Default selection" }));
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "OAI-SearchBot" })).toBeChecked());
  });

  // spec: AI-123
  // Bereich „llms.txt“: Zeile je Host und Datei, Detailansicht mit Zeilennummern je Befund; Optionen gehen an den Kern.
  it("zeigt den Bereich llms.txt mit Befunden je Zeile und sendet die Optionen", async () => {
    render(<AiSearchPanel />);
    fireEvent.click(await screen.findByRole("checkbox", { name: "Crawl linked URLs (internal only)" }));
    fireEvent.change(screen.getByRole("spinbutton", { name: "Size warning for llms-full.txt from (MB)" }), { target: { value: "20" } });
    fireEvent.click(screen.getByRole("button", { name: "Check llms.txt" }));
    await waitFor(() => expect(calls().at(-1)).toMatchObject({ tasks: ["llms"], llms: { crawlLinks: false, sizeWarningBytes: 20 * 1024 * 1024 } }));
    const table = await screen.findByRole("table", { name: "llms.txt" });
    expect(table.querySelectorAll("tbody tr")).toHaveLength(2);
    expect(screen.getByText("missing")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: `Findings for llms.txt on ${H}` }));
    expect(await screen.findByText("Line 7: heading_level (error)")).toBeTruthy();
    expect(screen.getByRole("table", { name: "Linked URLs" })).toBeTruthy();
    expect(screen.getByText(`${H}/fehlt.html`)).toBeTruthy();
  });

  // spec: AI-121 [M4]
  // Nachtrag 29.11.2026 (K4-80): Nach dem Ende der Crawl-Analyse liest der Bereich den gespeicherten Stand neu – die
  // Auswertung des Teilschritts „AI Search“ erscheint ohne „Zugriff auswerten“; die llms.txt bleibt ungeprüft.
  it("liest nach der Crawl-Analyse den gespeicherten Zugriff ohne Schaltfläche", async () => {
    useSession.setState({ analysisResult: null });
    render(<AiSearchPanel />);
    await screen.findByRole("checkbox", { name: "GPTBot" });
    expect(document.querySelectorAll("[data-empty-state='NO_DATA_YET']").length).toBe(2);
    stored = { ...results(true), llms: null };
    act(() => useSession.setState({ analysisResult: "done" }));
    expect(await screen.findByRole("table", { name: "AI crawler access" })).toBeTruthy();
    expect(calls().every((c) => (c.tasks as string[]).includes("results"))).toBe(true);
    expect(document.querySelectorAll("[data-empty-state='NO_DATA_YET']").length).toBe(1);
    useSession.setState({ analysisResult: null });
  });

  // spec: AI-121 [M4]
  // Ohne geöffneten Crawl: nur ein Hinweis, kein zweiter Leerzustand neben dem der Tabelle (UI-016); Deutsch.
  it("zeigt ohne Crawl nur einen Hinweis ohne eigenen Leerzustand, auch auf Deutsch", async () => {
    core.handlers.set("ai.searchRun", () => {
      throw { code: "NoCrawl", messageKey: "err-no-crawl", args: {}, retryable: false };
    });
    await act(async () => {
      await setLanguage("de");
    });
    render(<AiSearchPanel />);
    expect(await screen.findByText("Öffnen Sie einen Crawl, um den Zugriff der KI-Crawler und die llms.txt zu prüfen.")).toBeTruthy();
    // UI-016 (M4-S02b, Nacharbeit 2): kein eigener Leerzustand des Bereichs – den leeren Tab erklärt die Tabelle.
    expect(document.querySelector("[data-empty-state]")).toBeNull();
  });

  // spec: AI-121 [M4]
  // Plan M4 E1 (E-2 b): Der Bereich erscheint nur mit Schalter „KI (Vorschau)“ und aktivem Tab „AI Search“.
  it("erscheint nur mit Schalter an und aktivem Tab", async () => {
    useTabs.setState({ active: SEARCH_TAB });
    const { rerender } = render(<AiSearchHost />);
    expect(screen.queryByRole("complementary")).toBeNull();
    await act(async () => {
      await setAiPreview(true);
    });
    rerender(<AiSearchHost />);
    expect(await screen.findByRole("complementary", { name: "AI search checks" })).toBeTruthy();
    act(() => useTabs.setState({ active: "Internal" }));
    expect(screen.queryByRole("complementary")).toBeNull();
    await act(async () => {
      await setAiPreview(false);
    });
  });

  // E9: i18n de/en vollständig und gleich aufgebaut.
  it("hat dieselben Schlüssel in de und en", () => {
    const keys = (lang: string) => readFileSync(join(process.cwd(), "src", "features", "ai", "search", "i18n", `${lang}.ftl`), "utf8").split("\n").filter((l) => /^[a-z]/.test(l)).map((l) => l.split(" =")[0]);
    expect(keys("de")).toEqual(keys("en"));
    expect(keys("en").length).toBeGreaterThan(60);
  });
});
