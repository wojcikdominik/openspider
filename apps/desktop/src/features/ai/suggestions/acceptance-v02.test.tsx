// Unabhängige Abnahme M4-V02 (Oberfläche): Alt-Text- und H1-Vorschläge, Bildvorschau, Umsetzungskontrolle. Erwartungen nur
// aus 08 AI-070 (Nachtrag 22.12.2026: Bilder getrennt gezählt, Tab „Images“), AI-073 („leer lassen“, dekorativ nicht in der
// Massenaktion, „Bild anzeigen“), AI-074 (Option, keine Pixelregel), AI-076, AI-078 (Filter, Spalten, Status), AI-018
// (Sätze des Dialogs) und AI-026 (ohne Klick kein Abruf). Kern als MockCore.
// acceptance: independent
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { tabContextEntries } from "../../../app/mainRegions";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { useDetailSelection } from "../../detail/frame/selection";
import { ConsentBody } from "../consent/ConsentDialog";
import { setAiPreview } from "../preview";
import type { ConsentView } from "../settings/api";
import { SuggestionOptions } from "../settings/SuggestionOptions";
import { SuggestionsReviewHost } from "./host";
import { registerSuggestStart } from "./menu";
import { closeSuggestStart } from "./start";

const TAB = "AI Suggestions";
const DECORATIVE = 21;
const DESCRIBED = 22;
const PAGE = 1;
const PIXEL = "data:image/png;base64,iVBORw0KGgo=";

let core: MockCore;
let unregister: (() => void) | null = null;

const candidate = (index: number, value: string, valid = true, violations: string[] = []) =>
  ({ index, value, length: value.length, pixelWidth: null, valid, violations, round: 1, selected: index === 1 });

function detail(urlId: number) {
  if (urlId === PAGE) {
    return { urlId, address: "http://ai.test/ohne/", elements: [
      { element: "title", label: "Title", current: "Zelte", currentPixelWidth: 60, status: null, candidates: [] },
      { element: "h1", label: "H1", current: null, currentPixelWidth: null, status: "Valid", review: "Open", candidates: [candidate(1, "Zelte für den Sommer")] },
    ] };
  }
  const decorative = urlId === DECORATIVE;
  return { urlId, address: `http://ai.test/images/${urlId}.png`, elements: [{
    element: "alt", label: "alt", current: decorative ? null : "IMG 1", currentPixelWidth: null, status: "Valid", review: "Open", decorative,
    image: { alt: decorative ? null : "IMG 1", more: 0, pages: 3, page: "http://ai.test/a/" },
    candidates: decorative ? [candidate(1, "")] : [candidate(1, "Rotes Zelt am See"), candidate(2, "Bild von einem Zelt", false, ["prefix:bild von"])],
  }] };
}

function plan(args: { elements?: string[] }) {
  const elements = (args.elements ?? []).map((element) => {
    const urlIds = element === "alt" ? [31, 32, 33, 34] : [1, 2, 3, 4, 5, 6, 7];
    return { element, entries: urlIds.length, excluded: 0, urlIds };
  });
  return { elements, expectedMicroUsd: 0, confirmationRequired: false };
}

const ROWS = [
  { address: "http://ai.test/a/", element: "h1", accepted: "Zelte für den Sommer", current: "Zelte für den Sommer", status: "Implemented" },
  { address: "http://ai.test/b/", element: "title", accepted: "Neuer Titel", current: "Alter Titel", status: "Not Implemented" },
  { address: "http://ai.test/c/", element: "h1", accepted: "Neu", current: "Ganz anders", status: "Changed Differently" },
  { address: "http://ai.test/images/x.png", element: "alt", accepted: "", current: null, status: "URL not found" },
];

beforeEach(async () => {
  core = new MockCore();
  core.handlers.set("config.get", () => ({ config: { ai: { suggestions: { title: true } }, segments: { list: [] } } }));
  core.handlers.set("ai.suggestPlan", (a) => plan(a as { elements?: string[] }));
  core.handlers.set("ai.suggestDetail", (a) => detail((a as { urlId: number }).urlId));
  core.handlers.set("ai.suggestImage", () => ({ dataUrl: PIXEL, width: 48, height: 32 }));
  core.handlers.set("ai.suggestReview", (a) => {
    const n = (a as { urlIds: number[] }).urlIds.length;
    return { updated: n, accepted: n - 1, skipped: 1, decorative: 1, skippedUrlIds: [DECORATIVE], errors: [] };
  });
  core.handlers.set("crawls.list", () => [
    { crawl: { crawlId: "now", name: "Neu", startedAt: "2026-12-23T10:00:00Z" }, locked: false, canResume: false },
    { crawl: { crawlId: "before", name: "Alt", startedAt: "2026-12-01T10:00:00Z" }, locked: false, canResume: false },
  ]);
  core.handlers.set("ai.suggestImplementation", () => ({ rows: ROWS }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "de", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setLanguage("de");
    await setAiPreview(true);
  });
  useSession.setState({ crawl: { crawlId: "now", phase: "completed", mode: "spider", crawled: 9, queued: 0, discovered: 9 } as unknown as CrawlStatus, ops: {} });
  useTabs.setState({ active: TAB });
  useDetailSelection.getState().setSelection({ urlIds: [] });
  unregister = registerSuggestStart();
});

afterEach(() => {
  unregister?.();
  unregister = null;
  closeSuggestStart();
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null, ops: {} });
  useDetailSelection.getState().setSelection({ urlIds: [] });
});

const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args as Record<string, unknown>);
const language = (l: "de" | "en") => act(async () => { await setLanguage(l); });
const select = (urlIds: number[], focus = urlIds[0]!) => act(async () => { useDetailSelection.getState().setSelection({ urlIds, focus }); });
/** Fokus und Eingabetaste, ohne Maus. */
async function pressEnter(el: HTMLElement) {
  el.focus();
  expect(document.activeElement).toBe(el);
  await act(async () => {
    fireEvent.keyDown(el, { key: "Enter", code: "Enter" });
    fireEvent.keyUp(el, { key: "Enter", code: "Enter" });
  });
}

describe("Prüfbereich für Bilder", () => {
  // spec: AI-073
  // spec: AI-076
  // acceptance: independent
  it("zeigt „leer lassen (alt=\"\")“ für dekorative Bilder und übernimmt es einzeln (de, en, Tastatur)", async () => {
    render(<SuggestionsReviewHost />);
    await select([DECORATIVE]);
    expect(await screen.findByText(/leer lassen \(alt=""\)/)).toBeTruthy();
    await language("en");
    expect(await screen.findByText(/leave empty \(alt=""\)/)).toBeTruthy();
    await pressEnter(screen.getByRole("button", { name: "Accept" }));
    await waitFor(() => expect(calls("ai.suggestReview")).toHaveLength(1));
    expect(calls("ai.suggestReview")[0]).toMatchObject({ urlIds: [DECORATIVE], element: "alt", action: "accept", candidate: 1 });
  });

  // spec: AI-073
  // acceptance: independent
  it("Massenaktion meldet dekorative Bilder gezählt als offen", async () => {
    render(<SuggestionsReviewHost />);
    await select([DESCRIBED, DECORATIVE]);
    fireEvent.click(await screen.findByRole("button", { name: /^Kandidat 1 für 2 / }));
    await waitFor(() => expect(calls("ai.suggestReview")).toHaveLength(1));
    expect(calls("ai.suggestReview")[0]).toMatchObject({ urlIds: [DESCRIBED, DECORATIVE], element: "alt", action: "acceptFirst" });
    const message = await screen.findByTestId("ai-sugg-message");
    expect(message.textContent).toMatch(/1 übernommen/);
    expect(message.textContent).toMatch(/1 dekorative?s? Bild/);
  });

  // spec: AI-026
  // spec: AI-073
  // acceptance: independent
  it("„Bild anzeigen“: Auswahl ohne Abruf, Klick bzw. Eingabetaste genau einer, andere Zeile verwirft das Bild", async () => {
    const { container } = render(<SuggestionsReviewHost />);
    await select([DESCRIBED]);
    const show = await screen.findByRole("button", { name: "Bild anzeigen" });
    expect(calls("ai.suggestImage")).toHaveLength(0);
    expect(container.querySelector("img")).toBeNull();
    await pressEnter(show);
    await waitFor(() => expect(container.querySelector("img")?.getAttribute("src")).toBe(PIXEL));
    expect(calls("ai.suggestImage")).toEqual([{ urlId: DESCRIBED }]);
    await select([DECORATIVE]);
    await screen.findByText(/leer lassen/);
    expect(container.querySelector("img")).toBeNull();
    expect(calls("ai.suggestImage")).toHaveLength(1);
    await language("en");
    expect(screen.getByRole("button", { name: "Show image" })).toBeTruthy();
  });

  // spec: AI-073
  // spec: AI-074
  // spec: AI-075
  // acceptance: independent
  it("Alt-Text und H1 ohne Pixelbreite; Verstöße in Worten; ungültiger Kandidat nicht übernehmbar", async () => {
    render(<SuggestionsReviewHost />);
    await select([DESCRIBED]);
    const bad = await screen.findByRole("radio", { name: /Bild von einem Zelt/ });
    const region = screen.getByRole("complementary");
    expect(region.textContent).not.toMatch(/\d px/);
    expect(region.textContent).not.toMatch(/prefix:/);
    fireEvent.click(bad);
    expect(screen.getByRole("button", { name: "Übernehmen" })).toBeDisabled();
    await select([PAGE]);
    fireEvent.click(await screen.findByRole("button", { name: /H1/ }));
    expect(await screen.findByText(/Zelte für den Sommer/)).toBeTruthy();
    expect(screen.queryByTestId("ai-sugg-serp")).toBeNull();
  });
});

describe("Vorschläge erzeugen", () => {
  // spec: AI-070
  // acceptance: independent
  it("zählt Seiten und Bilder getrennt: „7 Seiten, 4 Bilder“ und 11 Einträge (de und en)", async () => {
    render(<SuggestionsReviewHost />);
    fireEvent.click(await screen.findByRole("button", { name: "Vorschläge erzeugen…" }));
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(within(dialog).getByRole("checkbox", { name: "Seitentitel" })).toBeChecked());
    expect(within(dialog).getByRole("checkbox", { name: /H1/ })).not.toBeChecked();
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Alt-Text" }));
    await waitFor(() => expect(dialog.textContent).toMatch(/7 Seiten, 4 Bilder/));
    expect(dialog.textContent).toMatch(/11 Einträge/);
    await language("en");
    await waitFor(() => expect(dialog.textContent).toMatch(/7 pages, 4 images/));
    expect(calls("ai.suggestPlan").at(-1)).toMatchObject({ elements: ["title", "alt"] });
  });

  // spec: AI-070
  // acceptance: independent
  it("Kontextmenü im Tab „Images“ öffnet den Dialog für die markierten Bilder mit dem Element Alt-Text", async () => {
    render(<SuggestionsReviewHost />);
    await select([31, 32, 33]);
    const entry = tabContextEntries("Images").find((e) => e.id === "ai-suggest-start");
    expect(entry?.label).toMatch(/^KI → /);
    await act(async () => { entry!.onAction?.(); });
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(within(dialog).getByRole("checkbox", { name: "Alt-Text" })).toBeChecked());
    expect(within(dialog).getByRole("checkbox", { name: "Seitentitel" })).not.toBeChecked();
    await waitFor(() => expect(calls("ai.suggestPlan").at(-1)).toMatchObject({ elements: ["alt"], scope: { kind: "selected", urlIds: [31, 32, 33] } }));
  });
});

describe("Umsetzung prüfen gegen einen früheren Crawl", () => {
  // spec: AI-078
  // acceptance: independent
  it("nur andere Crawls zur Wahl, fünf Spalten, Filter je Status (de, en, Tastatur)", async () => {
    render(<SuggestionsReviewHost />);
    await pressEnter(await screen.findByRole("button", { name: /^Umsetzung prüfen/ }));
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Prüfen" })).toBeEnabled());
    expect(calls("ai.suggestImplementation")).toHaveLength(0);
    await pressEnter(within(dialog).getByRole("button", { name: "Prüfen" }));
    await waitFor(() => expect(within(dialog).getAllByRole("columnheader")).toHaveLength(5));
    expect(calls("ai.suggestImplementation")).toEqual([{ previous: "before" }]);
    const rows = () => within(dialog).getAllByRole("row").slice(1);
    expect(rows()).toHaveLength(4);
    expect(rows()[3]!.textContent).toMatch(/leer lassen/);
    for (const [de, address] of [["Umgesetzt", "/a/"], ["Nicht umgesetzt", "/b/"], ["Anders geändert", "/c/"]] as const) {
      const filter = within(dialog).getByRole("button", { name: new RegExp(`^${de}`) });
      expect(filter.tabIndex).toBeGreaterThanOrEqual(0);
      fireEvent.click(filter);
      expect(filter).toHaveAttribute("aria-pressed", "true");
      expect(rows()).toHaveLength(1);
      expect(rows()[0]!.textContent).toContain(address);
    }
    await language("en");
    for (const en of [/^Implemented/, /^Not Implemented/i, /^Changed Differently/i, /^URL not found/i]) {
      expect(within(dialog).getByRole("button", { name: en })).toBeTruthy();
    }
    expect(core.calls.some((c) => /Run$|suggestImage/.test(c.cmd))).toBe(false);
  });
});

describe("Datenfluss bestätigen", () => {
  const view = (fields: string[], added: string[]): ConsentView => ({
    columns: ["Task", "Provider"], redaction: true, policy: {}, consentedProviders: [], csv: "", rows: [],
    images: { count: 4, hosts: 2, external: fields.includes("external_image") ? 1 : 0 },
    requests: [{ row: { key: { provider: "openai", task: "suggest-alt", fields }, cells: ["suggest-alt", "openai"], piiNotice: false, consentGiven: false }, previousFields: null, addedFields: added, piiNotice: false }],
  }) as unknown as ConsentView;

  // spec: AI-018
  // acceptance: independent
  it("nennt Bild- und Hostzahl und die beiden Sätze zu Bildern; ohne Bild nicht", async () => {
    const { container, rerender } = render(<ConsentBody view={view(["url", "image"], ["url", "image"])} />);
    const text = () => container.textContent ?? "";
    expect(text()).toContain("Die Bilder werden dafür kurz von der Website geladen und nicht gespeichert");
    expect(text()).toContain("Bilder werden nicht geschwärzt; sie können Personen zeigen");
    expect(text()).toMatch(/4.*2/);
    await language("en");
    expect(text()).toMatch(/not stored/);
    expect(text()).toMatch(/not redacted/);
    rerender(<ConsentBody view={view(["url", "title"], ["url"])} />);
    expect(text()).not.toMatch(/not stored/);
  });
});

describe("Option „H1 darf Title gleichen“", () => {
  // spec: AI-074
  // acceptance: independent
  it("ist Standard an und lässt sich in beide Richtungen umstellen (de, en)", async () => {
    let stored: Record<string, unknown> = {};
    const set = vi.fn((_path: string, value: Record<string, unknown>) => { stored = value; });
    const context = { draft: { get: () => stored, set } } as unknown as ConfigContextValue;
    const { rerender } = render(<ConfigProvider value={context}><SuggestionOptions /></ConfigProvider>);
    const box = () => screen.getByRole("checkbox", { name: /H1/ });
    expect(box()).toBeChecked();
    fireEvent.click(box());
    expect(stored.h1_may_equal_title).toBe(false);
    rerender(<ConfigProvider value={{ ...context }}><SuggestionOptions /></ConfigProvider>);
    expect(box()).not.toBeChecked();
    fireEvent.click(box());
    expect(stored.h1_may_equal_title).toBe(true);
    await language("en");
    expect(box()).toBeTruthy();
  });
});
