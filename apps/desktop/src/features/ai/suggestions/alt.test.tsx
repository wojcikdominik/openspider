// M4-V02: Alt-Text- und H1-Vorschläge im Prüfbereich und im Dialog (08 AI-070, AI-073, AI-074, AI-026) und die
// Umsetzungskontrolle (AI-078). Fixture: MockCore mit Antworten in der Form von `ai.suggest*`.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { getT, setLanguage } from "../../../i18n";
import { usePrefs } from "../../../state/prefs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { useDetailSelection } from "../../detail/frame/selection";
import { setAiPreview } from "../preview";
import { ImplementationDialog } from "./Implementation";
import { suggestContextEntries } from "./menu";
import { imageReason, offeredElements, violationText, type ElementDetail, type SuggestDetail } from "./model";
import { ReviewPanel } from "./ReviewPanel";
import { reloadTabsAfterSuggestRun } from "./run";
import { imageCounts, StartDialog } from "./StartDialog";
import { openSuggestStart, profileElements, useSuggestStart } from "./start";

const PIXEL = "data:image/png;base64,iVBORw0KGgo=";

function image(over: Partial<ElementDetail> = {}): SuggestDetail {
  return {
    urlId: 9,
    address: "http://ai.test/images/zelt.png",
    elements: [{
      element: "alt", label: "alt", current: null, currentPixelWidth: null, status: "Valid", provisional: false, violations: [],
      review: "Open", accepted: null, decorative: false, statusDetail: null,
      image: { alt: null, more: 0, pages: 3, page: "http://ai.test/" },
      candidates: [
        { index: 1, value: "Grünes Zelt am Seeufer", length: 22, pixelWidth: null, valid: true, violations: [], round: 1, selected: true },
        { index: 2, value: "Foto von einem Zelt", length: 19, pixelWidth: null, valid: false, violations: ["prefix:foto von"], round: 1, selected: false },
      ],
      ...over,
    }],
  };
}

let core: MockCore;
let current: SuggestDetail;
const calls = (name: string) => core.calls.filter((c) => c.cmd === name);

beforeEach(async () => {
  core = new MockCore();
  current = image();
  core.handlers.set("ai.suggestDetail", () => current);
  core.handlers.set("ai.suggestReview", () => ({ updated: 1, accepted: 1, skipped: 2, decorative: 1, skippedUrlIds: [], errors: [] }));
  core.handlers.set("ai.suggestImage", () => ({ dataUrl: PIXEL, width: 480, height: 300 }));
  setClient(createClient(core.transport("main")));
  setAiPreview(true);
  await act(async () => { await setLanguage("de"); });
  usePrefs.setState({ appearance: DEFAULT_APPEARANCE } as never);
});
afterEach(() => { cleanup(); setClient(null); setAiPreview(false); useSuggestStart.setState({ open: false }); });

describe("Prüfbereich für Bilder", () => {
  // spec: AI-073
  it("zeigt nur den Alt-Text, ohne Pixelbreite und SERP-Vorschau, mit Seitenzahl und Verstößen", async () => {
    render(<ReviewPanel urlId={9} selected={[9]} />);
    expect(await screen.findByText(/Grünes Zelt am Seeufer/)).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "Seitenelement" })).getAllByRole("button").map((b) => b.textContent)).toEqual(["Alt-Text"]);
    expect(screen.getByTestId("ai-sugg-pages")).toHaveTextContent("3 Seiten");
    expect(screen.getByText("(kein Alt-Attribut)")).toBeInTheDocument();
    expect(screen.getByText("22 Zeichen")).toBeInTheDocument();
    expect(screen.getByText("beginnt mit „foto von“")).toBeInTheDocument();
    expect(screen.queryByTestId("ai-sugg-serp")).toBeNull();
    expect(calls("detail.serpMeasure")).toHaveLength(0);
  });

  // spec: AI-073
  it("nennt einen fehlenden oder leeren Alt-Text auch bei weiteren abweichenden Einbindungen", async () => {
    current = image({ current: "(+1)", image: { alt: "", more: 1, pages: 2, page: "http://ai.test/" } });
    render(<ReviewPanel urlId={9} selected={[9]} />);
    expect(await screen.findByText('(leer, alt="") (+1)')).toBeInTheDocument();
  });

  // spec: AI-026
  it("lädt das Bild nur auf Klick, blendet es wieder aus und nennt sonst den Grund", async () => {
    render(<ReviewPanel urlId={9} selected={[9]} />);
    const show = await screen.findByRole("button", { name: "Bild anzeigen" });
    expect(calls("ai.suggestImage")).toHaveLength(0);
    fireEvent.click(show);
    expect(await screen.findByRole("img", { name: "Das gewählte Bild" })).toHaveAttribute("src", PIXEL);
    expect(calls("ai.suggestImage")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Bild ausblenden" }));
    expect(screen.queryByRole("img")).toBeNull();
    core.handlers.set("ai.suggestImage", () => ({ status: "Skipped (image unavailable)", detail: "robots" }));
    fireEvent.click(screen.getByRole("button", { name: "Bild anzeigen" }));
    await waitFor(() => expect(screen.getByTestId("ai-sugg-image-status")).toHaveTextContent("Die robots.txt sperrt das Bild."));
  });

  // spec: AI-073
  it("dekorative Bilder: „leer lassen“ einzeln übernehmen, in der Massenaktion eigens gezählt", async () => {
    current = image({ decorative: true, candidates: [{ index: 1, value: "", length: 0, pixelWidth: null, valid: true, violations: [], round: 1, selected: true }] });
    render(<ReviewPanel urlId={9} selected={[9, 10, 11]} />);
    expect(await screen.findByText('Kandidat 1: leer lassen (alt="")')).toBeInTheDocument();
    expect(screen.getByTestId("ai-sugg-decorative")).toHaveTextContent("Dekorativ");
    fireEvent.click(screen.getByRole("button", { name: "Übernehmen" }));
    await waitFor(() => expect(calls("ai.suggestReview")).toHaveLength(1));
    expect(calls("ai.suggestReview")[0]!.args).toMatchObject({ urlIds: [9], element: "alt", action: "accept", candidate: 1 });
    await waitFor(() => expect(screen.getByRole("button", { name: /markierte Bilder übernehmen/ })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: /markierte Bilder übernehmen/ }));
    await waitFor(() => expect(screen.getByTestId("ai-sugg-message")).toHaveTextContent(
      "1 übernommen, 1 ohne gültigen Vorschlag (bleiben offen). 1 dekoratives Bild bleibt offen, bitte einzeln prüfen."));
  });

  // spec: AI-020
  it("nennt den Grund eines nicht abrufbaren Bildes", async () => {
    current = image({ status: "Skipped (image unavailable)", statusDetail: "http_404", candidates: [] });
    render(<ReviewPanel urlId={9} selected={[9]} />);
    expect(await screen.findByTestId("ai-sugg-status-detail")).toHaveTextContent("Die Website antwortet mit HTTP 404.");
  });

  // spec: AI-073
  // spec: AI-074
  it("ordnet Elemente, Gründe und Verstöße zu", () => {
    const t = getT();
    const of = (...ids: string[]) => ({ urlId: 1, address: null, elements: ids.map((element) => ({ element })) }) as unknown as SuggestDetail;
    expect(offeredElements(of("alt"))).toEqual(["alt"]);
    expect(offeredElements(of("title", "meta_description", "h1"))).toEqual(["title", "meta_description", "h1"]);
    for (const d of ["robots", "private_target", "auth", "redirects", "timeout", "connection", "external"]) {
      expect(imageReason(t, "Skipped (image unavailable)", d)).not.toMatch(/^ai-/);
    }
    for (const v of ["filename", "same_as_title", "prefix:bild von"]) expect(violationText(t, v)).not.toBe(v);
    expect(profileElements({ ai: { suggestions: { title: false, h1: true, alt: true } } })).toEqual(["h1", "alt"]);
  });
});

describe("Dialog und Kontextmenü", () => {
  // spec: AI-070
  it("zählt Seiten und Bilder getrennt und nennt ausgelassene Bilder", async () => {
    core.handlers.set("config.get", () => ({ schemaVersion: 1, generator: "", config: { ai: { suggestions: { title: true, alt: true } } } }));
    core.handlers.set("ai.suggestPlan", () => ({ elements: [
      { element: "title", entries: 7, urlIds: [1, 2, 3, 4, 5, 6, 7] },
      { element: "alt", entries: 4, excluded: 2, urlIds: [21, 22, 23, 24] },
    ] }));
    openSuggestStart();
    render(<StartDialog />);
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(within(dialog).getByText("7 Seiten, 4 Bilder · 11 Einträge")).toBeInTheDocument());
    expect(within(dialog).getByText("2 Bilder werden ausgelassen (SVG oder größer als 20 MB).")).toBeInTheDocument();
    expect(imageCounts({ elements: [{ element: "title", entries: 1 }] })).toBeNull();
  });

  // spec: AI-070
  it("öffnet aus dem Tab „Images“ den Dialog mit Alt-Text und den markierten Bildern", async () => {
    useDetailSelection.getState().setSelection({ urlIds: [21, 22], focus: 21 });
    const { useSession } = await import("../../../state/session");
    useSession.setState({ crawl: { phase: "completed", crawlId: "c", owner: { controllable: true } }, ops: {} } as never);
    const [entry] = suggestContextEntries(getT(), "Images") as { label: string; onAction?: () => void }[];
    expect(entry!.label).toBe("KI → Alt-Texte für markierte Bilder vorschlagen…");
    entry!.onAction!();
    await waitFor(() => expect(useSuggestStart.getState().open).toBe(true));
    expect(useSuggestStart.getState().preset).toEqual({ scope: "selected", urlIds: [21, 22], elements: ["alt"] });
  });
});

// spec: AI-073
it("lädt den Tab-Katalog nach dem Lauf neu, solange „Images“ den Filter nicht hat", async () => {
  const { useSession } = await import("../../../state/session");
  const { useTabs } = await import("../../../state/tabs");
  let loads = 0;
  const op = (state: string) => ({ a: { labelKey: "op-ai-suggest", state } });
  const images = (filters: string[]) => [{ id: "Images", filters: filters.map((id) => ({ id })) }];
  useTabs.setState({ loaded: true, catalog: images(["All"]), load: async () => { loads += 1; } } as never);
  const off = reloadTabsAfterSuggestRun();
  useSession.setState({ ops: op("running") } as never);
  expect(loads).toBe(0);
  useSession.setState({ ops: op("done") } as never);
  expect(loads).toBe(1);
  // Ein Lauf, der zwischen zwei Ticks endet, war nie als „running“ zu sehen.
  const second = { b: { labelKey: "op-ai-suggest", state: "done" } };
  useSession.setState({ ops: { ...op("done"), ...second } } as never);
  expect(loads).toBe(2);
  useTabs.setState({ catalog: images(["All", "AI Alt Text Suggestions"]) } as never);
  useSession.setState({ ops: op("running") } as never);
  useSession.setState({ ops: op("done") } as never);
  expect(loads).toBe(2);
  off();
});

// spec: AI-078
describe("Umsetzung prüfen", () => {
  it("vergleicht mit dem gewählten früheren Crawl und filtert nach dem Ergebnis", async () => {
    const listing = (crawlId: string, name: string, startedAt: string) => ({ crawl: { crawlId, name, startedAt } });
    core.handlers.set("crawls.list", () => [listing("now", "Heute", "2026-12-23"), listing("old", "Vorher", "2026-12-01")]);
    core.handlers.set("ai.suggestImplementation", () => ({ rows: [
      { address: "http://ai.test/images/linie.png", element: "alt", accepted: "", current: null, status: "URL not available (404)" },
      { address: "http://ai.test/images/zelt.png", element: "alt", accepted: "Zelt", current: "Zelt", status: "Implemented" },
    ] }));
    render(<ImplementationDialog currentId="now" onClose={() => undefined} />);
    const run = await screen.findByRole("button", { name: "Prüfen" });
    await waitFor(() => expect(run).toBeEnabled());
    fireEvent.click(run);
    expect(await screen.findByText("2 übernommene Vorschläge geprüft")).toBeInTheDocument();
    expect(calls("ai.suggestImplementation")[0]!.args).toEqual({ previous: "old" });
    expect(screen.getAllByRole("row")).toHaveLength(3);
    expect(screen.getByRole("cell", { name: "URL nicht verfügbar (404)" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "URL nicht verfügbar (1)" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Umgesetzt (1)" }));
    expect(screen.getAllByRole("row")).toHaveLength(2);
    expect(screen.getByRole("cell", { name: "Umgesetzt" })).toBeInTheDocument();
  });
});
