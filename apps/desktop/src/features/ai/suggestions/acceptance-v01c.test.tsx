// Unabhängige Abnahme M4-V01c „Vorschläge starten“ (Oberfläche). Erwartungen nur aus 08 AI-070, Nachtrag 01.12.2026
// (Klärung K4-105): Schaltfläche „Vorschläge erzeugen…“ / „Generate suggestions…“ im Kopf des Prüfbereichs, auch ohne
// Zeilen; Kontextmenüeintrag „KI → Vorschläge für markierte URLs erzeugen…“ in „Page Titles“, „Meta Description“ und
// „AI Suggestions“, der in den Tab „AI Suggestions“ wechselt und den Dialog mit „markierte URLs“ öffnet; Dialog mit Elementen
// (Vorbelegung aus dem Profil), Geltungsbereich, Zahl der URLs und Einträge (URLs × gewählte Elemente), Fokus-Begriff-Datei;
// ausgegraut mit Grund bei laufendem, unterbrochenem, fremd geführtem Crawl und laufender KI-Operation (AI-020, AI-071);
// Schalter „KI“ aus → weder Schaltfläche noch Eintrag (05 UI-004). Kern als MockCore: `ai.suggestPlan` antwortet je
// Geltungsbereich mit einer festen URL-Menge.
// acceptance: independent
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { setLanguage } from "../../../i18n";
import { tabContextEntries } from "../../../app/mainRegions";
import { useSession } from "../../../state/session";
import { usePrefs } from "../../../state/prefs";
import { useTabs } from "../../../state/tabs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { useDetailSelection } from "../../detail/frame/selection";
import { setAiPreview } from "../preview";
import { SuggestionsReviewHost } from "./host";
import { registerSuggestStart } from "./menu";
import { closeSuggestStart } from "./start";

const TAB = "AI Suggestions";
const SEVEN = [1, 2, 3, 4, 5, 6, 7];
/** URL-Mengen des MockCore je Geltungsbereich. */
const SIZES = { default: 5, segment: 2, all: 12 } as const;

let core: MockCore;
let profile: { title?: boolean; meta?: boolean };
let unregister: (() => void) | null = null;
const ORIGINAL_SELECT = useTabs.getState().select;

function crawl(phase: CrawlStatus["phase"], owner?: CrawlStatus["owner"]): CrawlStatus {
  return { crawlId: "c-v01c", phase, mode: "spider", crawled: 13, queued: 0, discovered: 13, ...(owner ? { owner } : {}) } as unknown as CrawlStatus;
}

function plan(args: { elements?: string[]; scope?: { kind: string; urlIds?: number[] } }) {
  const kind = args.scope?.kind ?? "default";
  const urlIds = kind === "selected" ? [...(args.scope?.urlIds ?? [])] : Array.from({ length: SIZES[kind as keyof typeof SIZES] ?? 0 }, (_, i) => i + 1);
  const elements = (args.elements?.length ? args.elements : ["title"]).map((element) => ({ element, entries: urlIds.length, urlIds }));
  return { elements, expectedMicroUsd: 0, confirmationRequired: false };
}

beforeEach(async () => {
  core = new MockCore();
  profile = { title: true, meta: false };
  core.handlers.set("config.get", () => ({ config: { ai: { suggestions: profile }, segments: { list: [{ name: "Shop" }] } } }));
  core.handlers.set("ai.suggestPlan", (args) => plan(args as Parameters<typeof plan>[0]));
  core.handlers.set("ai.suggestDetail", (args) => ({ urlId: (args as { urlId: number }).urlId, address: null, elements: [] }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setLanguage("en");
    await setAiPreview(true);
  });
  useSession.setState({ crawl: crawl("completed"), ops: {} });
  useTabs.setState({ active: TAB });
  useDetailSelection.getState().setSelection({ urlIds: [] });
  unregister = registerSuggestStart();
});

afterEach(() => {
  unregister?.();
  unregister = null;
  useTabs.setState({ select: ORIGINAL_SELECT });
  closeSuggestStart();
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null, ops: {} });
  useDetailSelection.getState().setSelection({ urlIds: [] });
});

const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args as Record<string, unknown>);
const startButton = (name = "Generate suggestions…") => screen.findByRole("button", { name });
const entryOf = (tab: string) => tabContextEntries(tab).find((e) => e.id === "ai-suggest-start");

async function openDialog(name = "Generate suggestions…"): Promise<HTMLElement> {
  fireEvent.click(await startButton(name));
  return screen.findByRole("dialog");
}

async function countText(dialog: HTMLElement): Promise<string> {
  const status = within(dialog).getAllByRole("status").find((s) => s.hasAttribute("data-ai-suggest-entries"));
  expect(status, "Anzeige der Zahl der URLs und Einträge").toBeTruthy();
  await waitFor(() => expect(status!.textContent).toMatch(/\d+ URLs/));
  return status!.textContent ?? "";
}

describe("Schaltfläche im Kopf des Prüfbereichs", () => {
  // spec: AI-070 [M4]
  // acceptance: independent
  it("ist sichtbar und bedienbar, solange der Tab keine Zeilen hat (de und en)", async () => {
    render(<SuggestionsReviewHost />);
    const region = await screen.findByRole("complementary", { name: "Review AI suggestions" });
    const button = within(region).getByRole("button", { name: "Generate suggestions…" });
    expect(button).toBeEnabled();
    await act(async () => {
      await setLanguage("de");
    });
    expect(await screen.findByRole("button", { name: "Vorschläge erzeugen…" })).toBeEnabled();
  });

  // spec: AI-070 [M4]
  // acceptance: independent
  it("öffnet den Dialog mit Elementen aus dem Profil, Geltungsbereich Standard, Zahl und Fokus-Begriff-Datei", async () => {
    useDetailSelection.getState().setSelection({ urlIds: SEVEN, focus: 7 });
    render(<SuggestionsReviewHost />);
    const dialog = await openDialog();
    expect(screen.getByRole("dialog", { name: "Generate suggestions" })).toBe(dialog);
    await waitFor(() => expect(within(dialog).getByRole("checkbox", { name: "Title" })).toBeChecked());
    expect(within(dialog).getByRole("checkbox", { name: "Meta Description" })).not.toBeChecked();
    expect(within(dialog).getAllByRole("radio")).toHaveLength(4);
    for (const name of [/^Default/, /^Selected URLs/, /^Segment/, /^All indexable/]) expect(within(dialog).getByRole("radio", { name })).toBeTruthy();
    expect(within(dialog).getByRole("radio", { name: /^Default/ })).toBeChecked();
    expect(await countText(dialog)).toBe("5 URLs · 5 entries");
    const file = dialog.querySelector('input[type="file"]');
    expect(file, "Fokus-Begriff-Datei").toBeTruthy();
    expect(file!.getAttribute("accept") ?? "").toMatch(/csv/);
    expect(within(dialog).getByText(/Focus terms/)).toBeTruthy();
  });

  // spec: AI-070 [M4]
  // acceptance: independent
  it("übernimmt die Elemente des Profils (Title und Meta Description an)", async () => {
    profile = { title: true, meta: true };
    render(<SuggestionsReviewHost />);
    const dialog = await openDialog();
    await waitFor(() => expect(within(dialog).getByRole("checkbox", { name: "Meta Description" })).toBeChecked());
    expect(within(dialog).getByRole("checkbox", { name: "Title" })).toBeChecked();
    expect(await countText(dialog)).toBe("5 URLs · 10 entries");
  });
});

describe("Zahl der betroffenen URLs und Einträge", () => {
  // spec: AI-070 [M4]
  // acceptance: independent
  it("zeigt n URLs · m Einträge (URLs × gewählte Elemente) in en und wechselt mit Elementen und Geltungsbereich", async () => {
    useDetailSelection.getState().setSelection({ urlIds: SEVEN, focus: 7 });
    render(<SuggestionsReviewHost />);
    const dialog = await openDialog();
    fireEvent.click(within(dialog).getByRole("radio", { name: /^Selected URLs/ }));
    await waitFor(async () => expect(await countText(dialog)).toBe("7 URLs · 7 entries"));
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Meta Description" }));
    await waitFor(async () => expect(await countText(dialog)).toBe("7 URLs · 14 entries"));
    fireEvent.click(within(dialog).getByRole("radio", { name: /^All indexable/ }));
    await waitFor(async () => expect(await countText(dialog)).toBe("12 URLs · 24 entries"));
    const last = calls("ai.suggestPlan").at(-1)!;
    expect(last.scope).toEqual({ kind: "all" });
    expect([...(last.elements as string[])].sort()).toEqual(["meta_description", "title"]);
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Title" }));
    await waitFor(async () => expect(await countText(dialog)).toBe("12 URLs · 12 entries"));
    expect(calls("ai.suggestPlan").at(-1)!.elements).toEqual(["meta_description"]);
  });

  // spec: AI-070 [M4]
  // acceptance: independent
  it("zeigt dieselbe Zahl in de mit einem und mit zwei Elementen", async () => {
    await act(async () => {
      await setLanguage("de");
    });
    useDetailSelection.getState().setSelection({ urlIds: SEVEN, focus: 7 });
    render(<SuggestionsReviewHost />);
    const dialog = await openDialog("Vorschläge erzeugen…");
    fireEvent.click(within(dialog).getByRole("radio", { name: /^Markierte URLs/ }));
    await waitFor(async () => expect(await countText(dialog)).toBe("7 URLs · 7 Einträge"));
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Meta-Beschreibung" }));
    await waitFor(async () => expect(await countText(dialog)).toBe("7 URLs · 14 Einträge"));
  });
});

describe("Kontextmenü „KI → Vorschläge für markierte URLs erzeugen…“", () => {
  // spec: AI-070 [M4]
  // acceptance: independent
  it("steht in Page Titles, Meta Description und AI Suggestions (de und en), nicht in anderen Tabs", async () => {
    for (const tab of ["Page Titles", "Meta Description", TAB]) {
      expect(entryOf(tab)?.label, tab).toBe("AI → Generate suggestions for selected URLs…");
    }
    expect(entryOf("Internal")).toBeUndefined();
    expect(entryOf("H1")).toBeUndefined();
    await act(async () => {
      await setLanguage("de");
    });
    expect(entryOf("Page Titles")?.label).toBe("KI → Vorschläge für markierte URLs erzeugen…");
  });

  // spec: AI-070 [M4]
  // acceptance: independent
  it("wechselt aus Page Titles in den Tab AI Suggestions und öffnet den Dialog mit „markierte URLs“ und 7 URLs", async () => {
    // Ohne geladene Tab-Leiste (kein Kern) wechselt `select` nicht; der Wechsel selbst wird über den Aufruf geprüft, der echte
    // Tabwechsel im Playwright-Test `e2e/acceptance/v01c-start.spec.ts`.
    const selected: string[] = [];
    useTabs.setState({ active: "Page Titles", select: (tab: string) => { selected.push(tab); useTabs.setState({ active: tab }); } } as never);
    useDetailSelection.getState().setSelection({ urlIds: SEVEN, focus: 7 });
    render(<SuggestionsReviewHost />);
    const entry = entryOf("Page Titles")!;
    expect(entry.isDisabled ?? false).toBe(false);
    await act(async () => {
      entry.onAction?.();
    });
    await waitFor(() => expect(useTabs.getState().active).toBe(TAB));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("radio", { name: /^Selected URLs/ })).toBeChecked();
    expect(await countText(dialog)).toBe("7 URLs · 7 entries");
    expect(calls("ai.suggestPlan").at(-1)!.scope).toEqual({ kind: "selected", urlIds: SEVEN });
    expect(selected).toEqual([TAB]);
  });
});

describe("ausgegraut mit Grund", () => {
  const cases: [string, () => void, RegExp][] = [
    ["laufender Crawl", () => useSession.setState({ crawl: crawl("running") }), /./],
    ["unterbrochener Crawl", () => useSession.setState({ crawl: crawl("incomplete") }), /^Crawl was interrupted – resume or stop it first$/],
    ["fremd geführter Crawl", () => useSession.setState({ crawl: crawl("completed", { kind: "cli", pid: 4242, live: true, controllable: false }) }), /^started by cli \(PID 4242\) – control only there$/],
    ["laufende KI-Operation", () => useSession.setState({ ops: { op1: { opId: "op1", labelKey: "op-ai-decisions", done: 0, state: "running" } as OpStatus } }), /./],
  ];
  for (const [name, arrange, reason] of cases) {
    // spec: AI-070 [M4]
    // spec: AI-020 [M4]
    // spec: AI-071 [M4]
    // acceptance: independent
    it(`${name}: Schaltfläche und Kontextmenüeintrag deaktiviert, Grund angezeigt`, async () => {
      arrange();
      render(<SuggestionsReviewHost />);
      const button = await startButton();
      expect(button).toBeDisabled();
      const describedBy = button.getAttribute("aria-describedby");
      const text = (describedBy ? document.getElementById(describedBy)?.textContent : null) ?? "";
      expect(text, "Grund an der Schaltfläche").toMatch(reason);
      for (const tab of ["Page Titles", "Meta Description", TAB]) {
        const entry = entryOf(tab)!;
        expect(entry.isDisabled, tab).toBe(true);
        expect(entry.disabledReason ?? "", tab).toBe(text);
      }
      fireEvent.click(button);
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  }

  // spec: AI-070 [M4]
  // spec: AI-071 [M4]
  // acceptance: independent
  // AI-071 (Nachtrag K4-32, „Nicht anwendbar in 1.1“): Vorschläge laufen in 1.1 nicht in der KI-Warteschlange eines
  // laufenden Crawls; die automatische Ausführung während des Crawls gilt nur für Decision-Fragen (AI-039). Der Grund an
  // der Schaltfläche der Vorschläge darf deshalb nicht behaupten, die KI arbeite während des Crawls automatisch mit.
  it("laufender Crawl: der Grund behauptet keine automatische Mitarbeit der KI an den Vorschlägen", async () => {
    useSession.setState({ crawl: crawl("running") });
    render(<SuggestionsReviewHost />);
    const button = await startButton();
    const text = document.getElementById(button.getAttribute("aria-describedby") ?? "")?.textContent ?? "";
    expect(text).not.toMatch(/automatically|automatisch/);
    await act(async () => {
      await setLanguage("de");
    });
    const de = document.getElementById((await startButton("Vorschläge erzeugen…")).getAttribute("aria-describedby") ?? "")?.textContent ?? "";
    expect(de).not.toMatch(/automatisch/);
  });
});

describe("Schalter „KI“ aus", () => {
  // spec: UI-004 [M4]
  // spec: AI-070 [M4]
  // acceptance: independent
  it("weder Schaltfläche noch Kontextmenüeintrag", async () => {
    render(<SuggestionsReviewHost />);
    await startButton();
    await act(async () => {
      await setAiPreview(false);
    });
    await waitFor(() => expect(screen.queryByRole("button", { name: "Generate suggestions…" })).toBeNull());
    for (const tab of ["Page Titles", "Meta Description", TAB]) expect(entryOf(tab), tab).toBeUndefined();
  });
});

describe("Abbrechen", () => {
  // 08.12.2026 (Ja des Nutzers vom 08.12.2026, K2-63): `ai.costBudget` steht nicht mehr in dieser Liste. Der Bereich liest
  // damit beim Einhängen den Kostenstand des Ledgers für den Hinweis bei Sperre (AI-013, Nachtrag 08.12.2026, Befund A4-14);
  // die Abfrage ist lokal, sendet nichts an einen Anbieter und startet keinen Lauf. Lauf, Voranschlag und Einwilligung
  // bleiben geprüft.
  const SENDING = ["ai.suggestRun", "ai.costEstimate", "ai.decisionsRun"];
  // spec: AI-070 [M4]
  // spec: AI-012 [M4]
  // acceptance: independent
  it("„Abbrechen“ schließt den Dialog und startet nichts", async () => {
    render(<SuggestionsReviewHost />);
    const dialog = await openDialog();
    await countText(dialog);
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    for (const cmd of SENDING) expect(calls(cmd), cmd).toHaveLength(0);
    expect(core.calls.some((c) => /consent/i.test(c.cmd)), "keine Einwilligung angefragt").toBe(false);
  });

  // spec: AI-070 [M4]
  // acceptance: independent
  it("Escape schließt den Dialog und startet nichts", async () => {
    render(<SuggestionsReviewHost />);
    const dialog = await openDialog();
    await countText(dialog);
    fireEvent.keyDown(within(dialog).getByRole("checkbox", { name: "Title" }), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    for (const cmd of SENDING) expect(calls(cmd), cmd).toHaveLength(0);
  });
});
