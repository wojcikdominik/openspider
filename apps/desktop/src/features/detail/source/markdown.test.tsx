// Dritte Ansicht „Markdown“ im Quelltext-Fenster (OUT-289).
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ViewSource } from "./ViewSource";
import { MARKDOWN_DEFAULTS, normalizeMarkdownView } from "./markdown";
import { flushDetailState } from "../frame/persistence";
import { ORIGINAL_MARKDOWN, RENDERED_MARKDOWN } from "../rendered/fixtures/data";
import { callsOf, lang, selection, settle, setup, stubRanges, teardown } from "../rendered/testing";

// CodeMirror misst und zeichnet in jsdom; auf einem ausgelasteten Rechner braucht ein Test länger als die 5 s Vorgabe.
vi.setConfig({ testTimeout: 30_000 });
vi.mock("../../../app/windows", () => ({ openSettingsWindow: vi.fn().mockResolvedValue(undefined) }));
let ctx: ReturnType<typeof setup>;
const props = (rendering = true, htmlStored = true) => ({ selection, actions: ctx.actions, rendering, htmlStored, storeUncrawlable: false, positions: [], listMode: false });
beforeEach(async () => { stubRanges(); vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] }); ctx = setup(); await lang("en"); });
afterEach(async () => { cleanup(); await flushDetailState(); await teardown(); vi.useRealTimers(); vi.restoreAllMocks(); });
const pane = (side: "left" | "right") => document.querySelector(`[data-side="${side}"]`)!;
const text = (side: "left" | "right") => [...pane(side).querySelectorAll(".cm-line")].map(l => l.textContent).join("\n");
async function open() {
  render(<ViewSource {...props()} />); await settle(500);
  fireEvent.click(screen.getByRole("radio", { name: "Markdown" })); await settle(500);
}

describe("Markdown view", () => {
  // spec: OUT-289, UI-041
  it("shows both versions as Markdown, content area only and without page details by default", async () => {
    await open();
    expect(text("left")).toBe(ORIGINAL_MARKDOWN.join("\n")); expect(text("right")).toBe(RENDERED_MARKDOWN.join("\n"));
    expect(callsOf(ctx.core, "detail.sourceOpen").slice(-2)).toEqual(["original", "rendered"].map(which => ({ urlId: 1, which, mode: "markdown", pretty: false, markdown: { contentArea: true, frontMatter: false } })));
    expect(screen.getByRole("checkbox", { name: "Content area only" })).toBeChecked(); expect(screen.getByRole("checkbox", { name: "Add page details at the top" })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Format HTML (display only)" })).toBeDisabled();
  });
  // spec: OUT-289, UI-041
  it("compares original and rendered Markdown line by line", async () => {
    await open();
    fireEvent.click(screen.getByRole("checkbox", { name: "Show differences" })); await settle(500);
    expect(callsOf(ctx.core, "detail.sourceDiff")).toEqual([{ urlId: 1, mode: "lines", markdown: { contentArea: true, frontMatter: false } }]);
    expect(screen.getByTestId("diff-summary")).toHaveTextContent("+2 / −0 lines");
    expect(pane("right").querySelectorAll(".os-src-line-added")).toHaveLength(2);
  });
  // spec: OUT-289, UI-125
  it("remembers its switches in the UI state and reads them again", async () => {
    await open();
    fireEvent.click(screen.getByRole("checkbox", { name: "Content area only" })); fireEvent.click(screen.getByRole("checkbox", { name: "Add page details at the top" })); await settle(500);
    expect(callsOf(ctx.core, "detail.sourceOpen").at(-1)).toMatchObject({ mode: "markdown", markdown: { contentArea: false, frontMatter: true } });
    expect(text("left")).toMatch(/^---\nurl: /);
    await settle(1200);
    expect(callsOf(ctx.core, "uistate.save").at(-1)).toMatchObject({ state: { sourceMarkdown: { contentArea: false, frontMatter: true } } });
    cleanup(); await open();
    expect(screen.getByRole("checkbox", { name: "Content area only" })).not.toBeChecked(); expect(screen.getByRole("checkbox", { name: "Add page details at the top" })).toBeChecked();
  });
  // spec: OUT-289
  it("copies the active side and saves it as .md", async () => {
    const names: string[] = []; vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) { names.push(this.download); });
    const blobs: Blob[] = []; Object.assign(URL, { createObjectURL: (b: Blob) => { blobs.push(b); return "blob:x"; }, revokeObjectURL: vi.fn() });
    await open();
    fireEvent.click(screen.getByRole("button", { name: "Copy" })); expect(navigator.clipboard.writeText).toHaveBeenCalledWith(ORIGINAL_MARKDOWN.join("\n"));
    fireEvent.focus(pane("right").querySelector(".cm-content")!);
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Save as .md" })); await vi.advanceTimersByTimeAsync(50); });
    expect(names).toHaveLength(1); expect(names[0]).toMatch(/\.rendered\.md$/); expect(await blobs[0]!.text()).toBe(RENDERED_MARKDOWN.join("\n"));
  });
  // spec: OUT-289, UI-016
  it("points to the setting when no HTML is stored", async () => {
    ctx.options.config = { extraction: { store_html: false, store_rendered_html: false } };
    render(<ViewSource {...props(true, false)} />); await settle(300);
    expect(document.querySelector('[data-empty-state="HTML_NOT_STORED"]')).not.toBeNull(); expect(screen.queryByRole("radio", { name: "Markdown" })).toBeNull();
  });
  // spec: OUT-289, UI-121
  it("names the controls of the view in German", async () => {
    await lang("de"); render(<ViewSource {...props()} />); await settle(500);
    fireEvent.click(screen.getByRole("radio", { name: "Markdown" })); await settle(500);
    for (const name of ["Kopieren", "Als .md speichern"]) expect(screen.getByRole("button", { name })).toBeEnabled();
    expect(screen.getByRole("checkbox", { name: "Nur Inhaltsbereich" })).toBeChecked();
  });
  // spec: UI-125
  it("falls back to the defaults for damaged stored switches", () => {
    expect(normalizeMarkdownView(undefined)).toEqual(MARKDOWN_DEFAULTS);
    expect(normalizeMarkdownView({ contentArea: "x", frontMatter: true })).toEqual({ contentArea: true, frontMatter: true });
  });
});
