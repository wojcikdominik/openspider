// Unabhängige Abnahme „Fehler erneut prüfen“, Dialog und Zusammenfassung (Testagent; Grundlage allein die Spec: 05 UI-114 und
// 01 CRAWL-131, je Nachtrag 27.12.2026, dazu UI-002 für gesperrte Menüeinträge). Tests und Bericht des Bauers nicht
// gelesen. Tastaturbedienung und das Zusammenspiel mit dem echten Kern: `e2e/acceptance/error-recheck.independent.spec.ts`.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Providers } from "../../app/Providers";
import { getT, setLanguage } from "../../i18n";
import tick from "../../ipc/__fixtures__/Tick.json";
import { createClient, setClient } from "../../ipc/client";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { ErrorRecheckArgs } from "../../ipc/gen/ErrorRecheckArgs";
import type { ErrorRecheckResult } from "../../ipc/gen/ErrorRecheckResult";
import type { OpStatus } from "../../ipc/gen/OpStatus";
import { MockCore } from "../../ipc/transport/mock";
import { useSession } from "../../state/session";
import { runAction } from "../../ui/actions";
import { buildMenuModel } from "../../ui/menu/build";
import { allMenuContributions } from "../../ui/menu/registry";
import type { MenuContext } from "../../ui/menu/types";
import { RecheckBar, RecheckHost, useRecheck } from ".";

type Lang = "de" | "en";
const T = {
  de: {
    menu: "Crawl-Analyse", action: "Fehler erneut prüfen…", linking: "Verlinkende Seiten je Fehler", options: ["Keine", "10", "50", "Alle"],
    none: "Keine Antwort", start: "Prüfung starten", cancel: "Abbrechen", close: "Schließen",
    fixed: "Behoben", unlinked: "Nicht mehr verlinkt", failing: "Weiterhin Fehler", empty: /keine Fehlerseiten/i,
    incomplete: /nicht alle verlinkenden Seiten/i, unchecked: /verlinkende Seiten wurden nicht geprüft.*nicht mehr verlinkt/i, cancelled: /abgebrochen/i,
  },
  en: {
    menu: "Crawl Analysis", action: "Recheck Errors…", linking: "Linking pages per error", options: ["None", "10", "50", "All"],
    none: "No response", start: "Start check", cancel: "Cancel", close: "Close",
    fixed: "Fixed", unlinked: "No longer linked", failing: "Still failing", empty: /no error pages/i,
    incomplete: /not all linking pages/i, unchecked: /linking pages were not checked.*no longer linked/i, cancelled: /cancelled/i,
  },
} as const;
const LANGS: Lang[] = ["de", "en"];

const crawl = (patch: object = {}) => ({ ...tick.crawl, phase: "completed", ...patch }) as unknown as CrawlStatus;
const session = (patch: object) => act(() => useSession.setState(patch));
const op = (patch: Partial<OpStatus>): OpStatus => ({ opId: "r1", labelKey: "op-error-recheck", done: 0, total: 9, state: "running", ...patch });

let core: MockCore;
let groups: { clientErrors: number; serverErrors: number; noResponse: number };
const LINKING = { none: 0, ten: 10, fifty: 50, all: 1200 } as const;

beforeEach(async () => {
  core = new MockCore();
  groups = { clientErrors: 12, serverErrors: 3, noResponse: 4 };
  // Zahl der abzurufenden URLs: gewählte Fehlerseiten und eine von der Einstellung abhängige Zahl verlinkender Seiten.
  core.handlers.set("crawl.errorRecheckPreview", (raw) => {
    const a = raw as ErrorRecheckArgs;
    const errors = (a.clientErrors ? groups.clientErrors : 0) + (a.serverErrors ? groups.serverErrors : 0) + (a.noResponse ? groups.noResponse : 0);
    return { ...groups, urls: errors ? errors + LINKING[a.linkingPages] : 0 };
  });
  core.handlers.set("crawl.errorRecheck", () => ({ opId: "r1" }));
  core.handlers.set("op.cancel", () => null);
  setClient(createClient(core.transport()));
  useSession.setState({ seq: -1, crawl: crawl(), analysis: null, ops: {}, notices: [] });
  useRecheck.setState({ dialog: null, operation: null, stale: false });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  await setLanguage("en");
});

const click = (el: HTMLElement) => fireEvent.click(el);
const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args);
async function mount(lang: Lang) {
  await setLanguage(lang);
  render(<Providers><RecheckHost /><RecheckBar /></Providers>);
}
async function openDialog(lang: Lang) {
  await mount(lang);
  act(() => { runAction("crawl.errorRecheck", { source: "menu" }); });
  return { dialog: await screen.findByRole("dialog") };
}
const startButton = (dialog: HTMLElement, lang: Lang) => within(dialog).getByRole("button", { name: T[lang].start });
/** Menü „Crawl-Analyse“ mit dem Eintrag, wie es das Hauptmenü bekommt. */
function entry(lang: Lang) {
  const model = buildMenuModel(allMenuContributions(), { platform: "mac", lang, t: getT(), ctx: {} as MenuContext, native: false });
  const menu = model.menus.find((m) => m.id === "crawlAnalysis");
  return { menu, item: menu?.items.find((i) => i.action === "crawl.errorRecheck") };
}
/** Prüfung gestartet und beendet; liefert die Zusammenfassung. */
async function summary(lang: Lang, result: Partial<ErrorRecheckResult>, option = 1) {
  const { dialog } = await openDialog(lang);
  click(within(dialog).getByRole("button", { name: new RegExp(T[lang].linking) }));
  click((await screen.findAllByRole("option"))[option]!);
  await waitFor(() => expect(startButton(dialog, lang)).toBeEnabled());
  click(startButton(dialog, lang));
  await waitFor(() => expect(calls("crawl.errorRecheck")).toHaveLength(1));
  const full: ErrorRecheckResult = { checked: 0, fixed: 0, unlinked: 0, failing: 0, incompleteLinks: 0, unchecked: 0, cancelled: false, ...result };
  session({ ops: { r1: op({ done: 9, state: "done", result: full as unknown as OpStatus["result"] }) } });
  return { shown: await screen.findByRole("dialog") };
}
const value = (box: HTMLElement, label: string) => {
  const term = within(box).getAllByRole("term").find((t) => t.textContent === label);
  if (!term) throw new Error(`${label} fehlt: ${box.textContent}`);
  return term.nextElementSibling?.textContent;
};

describe.each(LANGS)("%s", (lang) => {
  const t = T[lang];

  // spec: UI-114
  // acceptance: independent
  it("das Menü „Crawl-Analyse“ enthält die Aktion, sie öffnet den Dialog", async () => {
    await mount(lang);
    const { menu, item } = entry(lang);
    expect(menu?.label).toBe(t.menu);
    expect(item).toMatchObject({ label: t.action, enabled: true });
    act(() => { runAction("crawl.errorRecheck", { source: "menu" }); });
    expect(await screen.findByRole("dialog", { name: new RegExp(t.action.replace("…", ""), "i") })).toBeVisible();
    expect(calls("crawl.errorRecheck"), "Öffnen startet nichts").toEqual([]);
  });

  // spec: UI-114
  // spec: CRAWL-131
  // acceptance: independent
  it("je Gruppe Anzahl und Kästchen (alle an), Standard 10, Zahl der URLs folgt der Auswahl", async () => {
    const { dialog } = await openDialog(lang);
    const box = (name: RegExp) => within(dialog).getByRole("checkbox", { name });
    await waitFor(() => expect(box(/4xx/i)).toHaveAccessibleName(expect.stringContaining("12")));
    expect(within(dialog).getAllByRole("checkbox")).toHaveLength(3);
    expect(box(/5xx/i)).toHaveAccessibleName(expect.stringContaining("3"));
    expect(box(new RegExp(t.none, "i"))).toHaveAccessibleName(expect.stringContaining("4"));
    for (const b of within(dialog).getAllByRole("checkbox")) expect(b).toBeChecked();
    const linking = within(dialog).getByRole("button", { name: new RegExp(t.linking) });
    expect(linking).toHaveTextContent("10");
    await waitFor(() => expect(dialog).toHaveTextContent(/\b29 URLs/));

    click(box(/4xx/i));
    await waitFor(() => expect(dialog).toHaveTextContent(/\b17 URLs/));
    expect(box(/4xx/i), "die Anzahl der abgewählten Gruppe bleibt stehen").toHaveAccessibleName(expect.stringContaining("12"));

    click(linking);
    const options = await screen.findAllByRole("option");
    expect(options.map((o) => o.textContent)).toEqual(t.options);
    click(options[3]!);
    await waitFor(() => expect(dialog).toHaveTextContent(lang === "de" ? /1\.207 URLs/ : /1,207 URLs/));

    click(startButton(dialog, lang));
    await waitFor(() => expect(calls("crawl.errorRecheck")).toEqual([
      { crawlId: tick.crawl.crawlId, clientErrors: false, serverErrors: true, noResponse: true, linkingPages: "all" },
    ]));
  });

  // spec: UI-114
  // acceptance: independent
  it("ohne gewählte Gruppe lässt sich nichts starten", async () => {
    const { dialog } = await openDialog(lang);
    for (const b of within(dialog).getAllByRole("checkbox")) click(b);
    await waitFor(() => expect(dialog).toHaveTextContent(/\b0 URLs/));
    expect(startButton(dialog, lang)).toBeDisabled();
  });

  // spec: UI-114
  // acceptance: independent
  it("Crawl ohne Fehlerseiten: der Dialog sagt das und lässt sich nicht starten", async () => {
    groups = { clientErrors: 0, serverErrors: 0, noResponse: 0 };
    const { dialog } = await openDialog(lang);
    expect(await within(dialog).findByText(t.empty)).toBeVisible();
    expect(startButton(dialog, lang)).toBeDisabled();
    click(startButton(dialog, lang));
    expect(calls("crawl.errorRecheck")).toEqual([]);
  });

  // spec: UI-114
  // acceptance: independent
  it("Fortschritt mit Abbrechen, danach die Zusammenfassung", async () => {
    const { dialog } = await openDialog(lang);
    await waitFor(() => expect(startButton(dialog, lang)).toBeEnabled());
    click(startButton(dialog, lang));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    session({ ops: { r1: op({ done: 4 }) } });
    const bar = screen.getByRole("progressbar");
    expect(bar).toHaveAttribute("value", "4");
    expect(bar).toHaveAttribute("max", "9");
    click(screen.getByRole("button", { name: t.cancel }));
    expect(calls("op.cancel")).toEqual([{ opId: "r1" }]);

    session({ ops: { r1: op({ done: 5, state: "done", result: { checked: 5, fixed: 5, unlinked: 0, failing: 0, incompleteLinks: 0, unchecked: 14, cancelled: true } }) } });
    const shown = await screen.findByRole("dialog");
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(value(shown, t.fixed)).toBe("5");
    expect(shown).toHaveTextContent(t.cancelled);
    expect(shown, "nennt die Zahl der nicht geprüften").toHaveTextContent(/\b14\b/);
  });

  // spec: UI-114
  // spec: CRAWL-131
  // acceptance: independent
  it("die Zusammenfassung nennt die drei Ergebnisse und nur zutreffende Hinweise", async () => {
    const { shown } = await summary(lang, { checked: 1236, fixed: 1200, unlinked: 25, failing: 11 });
    expect(value(shown, t.fixed)).toBe(lang === "de" ? "1.200" : "1,200");
    expect(value(shown, t.unlinked)).toBe("25");
    expect(value(shown, t.failing)).toBe("11");
    expect(shown).not.toHaveTextContent(t.incomplete);
    expect(shown).not.toHaveTextContent(t.cancelled);
    click(within(shown).getByRole("button", { name: t.close }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  // spec: UI-114
  // spec: CRAWL-131
  // acceptance: independent
  it.each([1, 7])("die Zusammenfassung nennt %i Fehlerseiten mit unvollständig geprüften Links", async (n) => {
    const { shown } = await summary(lang, { checked: 19, failing: 19, incompleteLinks: n });
    const hint = within(shown).getByText(t.incomplete);
    expect(hint).toHaveTextContent(new RegExp(`\\b${n}\\b`));
    expect(shown).not.toHaveTextContent(t.cancelled);
  });

  // spec: UI-114
  // spec: CRAWL-131
  // acceptance: independent
  it.each([0, 1, 2, 3])("Einstellung %i: nur bei „keine“ sagt ein Satz, dass verlinkende Seiten nicht geprüft wurden", async (option) => {
    const { shown } = await summary(lang, { checked: 19, failing: 19 }, option);
    if (option === 0) expect(shown).toHaveTextContent(t.unchecked);
    else expect(shown).not.toHaveTextContent(t.unchecked);
    expect(shown).not.toHaveTextContent(t.incomplete);
  });

  // spec: UI-114
  // acceptance: independent
  it("Dialog und Zusammenfassung sind vollständig übersetzt", async () => {
    const other = T[lang === "de" ? "en" : "de"];
    const { dialog } = await openDialog(lang);
    await waitFor(() => expect(startButton(dialog, lang)).toBeEnabled());
    const texts = [dialog.textContent ?? ""];
    click(startButton(dialog, lang));
    session({ ops: { r1: op({ state: "done", result: { checked: 3, fixed: 1, unlinked: 1, failing: 1, incompleteLinks: 1, unchecked: 2, cancelled: true } }) } });
    texts.push((await screen.findByRole("dialog")).textContent ?? "");
    for (const text of texts) {
      expect(text, "kein Schlüssel statt Text").not.toMatch(/recheck-|\{/);
      for (const foreign of [other.linking, other.none, other.start, other.fixed, other.unlinked, other.failing]) expect(text).not.toContain(foreign);
    }
  });

  // spec: UI-114
  // spec: UI-002
  // acceptance: independent
  it("gesperrt mit Grund: kein Crawl, laufender Crawl, nur lesbare Datei, laufendes „Erneut crawlen“", async () => {
    await mount(lang);
    const cases: [string, object, RegExp][] = [
      ["kein Crawl", { crawl: null, ops: {} }, lang === "de" ? /kein Crawl/i : /no crawl/i],
      ["läuft", { crawl: crawl({ phase: "running" }), ops: {} }, lang === "de" ? /läuft/i : /running/i],
      ["nur lesen", { crawl: crawl({ owner: { ...tick.crawl.owner, controllable: false } }), ops: {} }, lang === "de" ? /lesen/i : /read-only/i],
      ["anderer Vorgang", { crawl: crawl(), ops: { x: op({ opId: "x", labelKey: "op-recrawl" }) } }, lang === "de" ? /Vorgang/i : /operation/i],
    ];
    for (const [name, state, reason] of cases) {
      session(state);
      const { item } = entry(lang);
      expect(item?.enabled, name).toBe(false);
      expect(item?.disabledReason, name).toMatch(reason);
      act(() => { runAction("crawl.errorRecheck", { source: "menu" }); });
      expect(screen.queryByRole("dialog"), name).toBeNull();
    }
    for (const phase of ["completed", "paused"]) {
      session({ crawl: crawl({ phase }), ops: {} });
      expect(entry(lang).item?.enabled, phase).toBe(true);
    }
    expect(calls("crawl.errorRecheck")).toEqual([]);
  });
});
