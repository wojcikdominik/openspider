// Unabhängige Abnahme OUT-289, Ansicht im Quelltext-Fenster: dritte Darstellung „Markdown“, gemerkte Schalter (UI-125), Kopieren,
// „Als .md speichern“, zeilenbasierter Vergleich, Hinweis ohne gespeichertes HTML (UI-016). Quellen: 06 OUT-289, 05 UI-041.
// acceptance: independent
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ViewSource } from "./ViewSource";
import { flushDetailState } from "../frame/persistence";
import { callsOf, lang, selection, settle, setup, stubRanges, teardown } from "../rendered/testing";

vi.setConfig({ testTimeout: 30_000 });
vi.mock("../../../app/windows", () => ({ openSettingsWindow: vi.fn().mockResolvedValue(undefined) }));

interface OpenArgs { which: string; mode: string; markdown?: { contentArea: boolean; frontMatter: boolean } }
/** Eigener Kern: Jede Schalterstellung ergibt einen eigenen Text, damit die Ansicht nichts vermischen kann. */
const text = (a: OpenArgs) => a.mode !== "markdown" ? [`${a.mode} ${a.which}`]
  : [...(a.markdown?.frontMatter ? ["---", 'url: "https://site.test/"', "---", ""] : []), ...(a.markdown?.contentArea === false ? ["NAVI", ""] : []), "# Größe", "", `Text ${a.which}`, ""];

let ctx: ReturnType<typeof setup>;
beforeEach(async () => {
  stubRanges(); vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] }); ctx = setup(); await lang("de");
  const docs = new Map<string, string[]>();
  ctx.core.handlers.set("detail.sourceOpen", raw => {
    const a = raw as OpenArgs; const id = JSON.stringify(a); const lines = text(a); docs.set(id, lines);
    return { docId: id, lines: lines.length, bytes: lines.join("\n").length };
  });
  ctx.core.handlers.set("detail.sourceLines", raw => { const a = raw as { docId: string; from: number; count: number }; return docs.get(a.docId)!.slice(a.from, a.from + a.count); });
});
afterEach(async () => { cleanup(); await flushDetailState(); await teardown(); vi.useRealTimers(); vi.restoreAllMocks(); });

const show = async (rendering = true, htmlStored = true) => {
  const view = render(<ViewSource selection={selection} actions={ctx.actions} rendering={rendering} htmlStored={htmlStored} storeUncrawlable={false} positions={[]} listMode={false} />);
  await settle(500); return view;
};
const content = (side: "left" | "right") => [...document.querySelectorAll(`[data-side="${side}"] .cm-line`)].map(line => line.textContent);
const markdown = async () => { fireEvent.click(screen.getByRole("radio", { name: "Markdown" })); await settle(500); };
const box = (name: string) => screen.getByRole("checkbox", { name });
const toggle = async (name: string) => { fireEvent.click(box(name)); await settle(500); };
const lastOpen = () => callsOf(ctx.core, "detail.sourceOpen").at(-1) as OpenArgs;

describe("Quelltext als Markdown", () => {
  // spec: OUT-289
  // spec: UI-041
  // acceptance: independent
  it("bietet Markdown als dritte Darstellung an und zeigt beide Fassungen", async () => {
    await show();
    expect(screen.getAllByRole("radio").map(r => (r as HTMLInputElement).value)).toEqual(["html", "text", "markdown"]);
    expect(screen.queryByRole("checkbox", { name: "Nur Inhaltsbereich" })).toBeNull();
    await markdown();
    expect(content("left")).toEqual(["# Größe", "", "Text original", ""]);
    expect(content("right")).toEqual(["# Größe", "", "Text rendered", ""]);
    // Vorgaben der Ansicht: Inhaltsbereich an, Kopfdaten aus.
    expect(box("Nur Inhaltsbereich")).toBeChecked(); expect(box("Kopfdaten voranstellen")).not.toBeChecked();
    expect(lastOpen().markdown).toEqual({ contentArea: true, frontMatter: false });
    fireEvent.click(screen.getByRole("radio", { name: "HTML" })); await settle(500);
    expect(content("left")).toEqual(["html original"]);
  });

  // spec: OUT-289
  // spec: UI-125
  // acceptance: independent
  it("wendet die Schalter an und merkt sie sich im UI-Zustand", async () => {
    ctx.core.uiState = { version: 1, state: { fremd: { bleibt: 1 } } };
    const first = await show(); await markdown();
    await toggle("Nur Inhaltsbereich"); await toggle("Kopfdaten voranstellen");
    expect(content("left")).toEqual(["---", 'url: "https://site.test/"', "---", "", "NAVI", "", "# Größe", "", "Text original", ""]);
    await settle(1500); await flushDetailState();
    expect(callsOf(ctx.core, "uistate.save").length).toBeGreaterThan(0);
    expect(ctx.core.uiState.state).toMatchObject({ fremd: { bleibt: 1 } });
    first.unmount();
    await show(); await markdown();
    expect(box("Nur Inhaltsbereich")).not.toBeChecked(); expect(box("Kopfdaten voranstellen")).toBeChecked();
    expect(content("left")).toContain("NAVI");
  });

  // spec: OUT-289
  // spec: UI-125
  // acceptance: independent
  it("fällt bei unbrauchbarem gespeichertem Zustand auf die Vorgaben zurück", async () => {
    // Den Schlüssel legt die App selbst an; danach steht dort Unsinn.
    const first = await show(); await markdown(); await toggle("Kopfdaten voranstellen"); await settle(1500); await flushDetailState(); first.unmount();
    const state = ctx.core.uiState.state as Record<string, unknown>;
    for (const key of Object.keys(state)) state[key] = "kaputt";
    await show(); await markdown();
    expect(box("Nur Inhaltsbereich")).toBeChecked(); expect(box("Kopfdaten voranstellen")).not.toBeChecked();
  });

  // spec: OUT-289
  // acceptance: independent
  it("kopiert und speichert genau den gezeigten Text der aktiven Seite", async () => {
    await show(); await markdown();
    fireEvent.click(screen.getByRole("button", { name: "Kopieren" })); await settle(0);
    expect(navigator.clipboard.writeText).toHaveBeenLastCalledWith("# Größe\n\nText original\n");
    fireEvent.focus(document.querySelector('[data-side="right"] .cm-content')!); await settle(200);
    fireEvent.click(screen.getByRole("button", { name: "Kopieren" })); await settle(0);
    expect(navigator.clipboard.writeText).toHaveBeenLastCalledWith("# Größe\n\nText rendered\n");

    const blobs: Blob[] = []; const names: string[] = [];
    Object.assign(URL, { createObjectURL: (blob: Blob) => { blobs.push(blob); return "blob:x"; }, revokeObjectURL: () => undefined });
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) { names.push(this.download); });
    fireEvent.click(screen.getByRole("button", { name: "Als .md speichern" })); await settle(100);
    expect(names).toHaveLength(1); expect(names[0]).toMatch(/\.md$/);
    vi.useRealTimers();
    const bytes = await new Promise<ArrayBuffer>((resolve, reject) => {
      const reader = new FileReader(); reader.onload = () => resolve(reader.result as ArrayBuffer); reader.onerror = () => reject(reader.error ?? new Error("read")); reader.readAsArrayBuffer(blobs[0]!);
    });
    // UTF-8 ohne BOM, LF.
    expect([...new Uint8Array(bytes)]).toEqual([...new TextEncoder().encode("# Größe\n\nText rendered\n")]);
  });

  // spec: OUT-289
  // spec: UI-041
  // acceptance: independent
  it("vergleicht zeilenweise mit denselben Schaltern wie die Ansicht", async () => {
    await show(); await markdown(); await toggle("Kopfdaten voranstellen"); await toggle("Unterschiede anzeigen");
    expect(callsOf(ctx.core, "detail.sourceDiff").at(-1)).toEqual({ urlId: 1, mode: "lines", markdown: { contentArea: true, frontMatter: true } });
    expect(screen.getByTestId("diff-summary")).toHaveTextContent(/Zeilen$/);
    const before = callsOf(ctx.core, "detail.sourceDiff").length;
    await toggle("Nur Inhaltsbereich");
    expect(callsOf(ctx.core, "detail.sourceDiff").length).toBe(before + 1);
    expect(callsOf(ctx.core, "detail.sourceDiff").at(-1)).toMatchObject({ markdown: { contentArea: false, frontMatter: true } });
  });

  // spec: OUT-289
  // spec: UI-016
  // acceptance: independent
  it("zeigt ohne gespeichertes HTML den Hinweis auf die Einstellung und fragt den Kern nicht", async () => {
    ctx.options.config = { extraction: { store_html: false, store_rendered_html: false } };
    await show(true, false);
    expect(document.querySelector('[data-empty-state="HTML_NOT_STORED"]')).not.toBeNull();
    expect(callsOf(ctx.core, "detail.sourceOpen")).toEqual([]);
  });

  // spec: OUT-289
  // acceptance: independent
  it("ist auf Englisch bedienbar", async () => {
    await lang("en"); await show(); await markdown();
    for (const name of ["Copy", "Save as .md"]) expect(screen.getByRole("button", { name })).toBeEnabled();
    expect(screen.queryByText(/Kopfdaten|Inhaltsbereich|speichern/)).toBeNull();
  });
});
