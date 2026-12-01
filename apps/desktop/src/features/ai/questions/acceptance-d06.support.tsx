// Gemeinsame Hilfen der unabhängigen Abnahme M4-D06 (Vitest): MockCore mit festen Antworten der Fragen-Commands, Öffnen des
// Bibliotheksdialogs und Zugriffe auf Zeilen, Dialoge und Schaltflächen. Benutzt von `acceptance-d06.test.tsx` und
// `acceptance-d06.zeitbudget.test.tsx`; enthält selbst keine Tests.
// acceptance: independent
import { afterEach, beforeEach, expect } from "vitest";
import { act, cleanup, fireEvent, render, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { setAiPreview } from "../preview";
import type { QuestionRow, QuestionsView } from "./api";
import { openQuestionLibrary, QuestionLibraryDialog, useQuestionLibrary } from "./LibraryDialog";

export function q(id: string, name: string, origin: "system" | "user", extra: Partial<QuestionRow> = {}): QuestionRow {
  const segment = extra.segment ?? null;
  return {
    id,
    name,
    version: origin === "system" ? "1.0.0" : "1.2.0",
    type: "predicate",
    subject: "page",
    origin,
    active: false,
    state: "ok",
    segment,
    template: false,
    notices: [],
    errors: [],
    definition: {
      id,
      version: origin === "system" ? "1.0.0" : "1.2.0",
      name,
      type: "predicate",
      instructions: "The page names a price.",
      subject: "page",
      inputs: ["url", "title"],
      ...(segment ? { scope: { segment } } : {}),
    },
    ...extra,
  };
}

export let core: MockCore;
export let view: QuestionsView;

export function freshView(): QuestionsView {
  return {
    system: [q("page-type", "AI Page Type", "system"), q("soft-404", "AI Soft 404", "system")],
    user: [q("alpha", "Alpha Check", "user"), q("blog-tone", "Blog Tone", "user", { segment: "Blog" })],
    active: [],
    segments: ["Blog"],
    storedVersions: {},
  };
}

export const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);
export const aiCalls = () => core.calls.filter((c) => c.cmd.startsWith("ai."));

/** Meldet MockCore, Einstellungen und Sprache je Test an bzw. räumt danach auf (in jeder Testdatei auf oberster Ebene aufrufen). */
export function useD06Core(): void {
  beforeEach(async () => {
    core = new MockCore();
    view = freshView();
    core.handlers.set("ai.questionsList", () => structuredClone(view));
    core.handlers.set("ai.questionsSave", (a) => {
      const args = a as { text: string; dryRun?: boolean };
      return { ok: true, saved: !args.dryRun, id: "x", version: "1.0.0", errors: [], warnings: [] };
    });
    core.handlers.set("ai.questionsActivate", (a) => {
      const { id, active } = a as { id: string; active: boolean };
      view.active = active ? [...view.active.filter((x) => x !== id), id] : view.active.filter((x) => x !== id);
      for (const r of [...view.system, ...view.user]) if (r.id === id) r.active = active;
      return { ok: true, errors: [], active: view.active };
    });
    setClient(createClient(core.transport("main")));
    usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
    await usePrefs.getState().load();
    await act(async () => {
      await setLanguage("en");
    });
  });

  afterEach(async () => {
    cleanup();
    useQuestionLibrary.setState({ open: false, onChanged: null });
    setClient(null);
    await act(async () => {
      await setLanguage("en");
    });
  });
}

export async function previewOn() {
  await act(async () => {
    await setAiPreview(true);
  });
}

export async function language(lang: "de" | "en") {
  await act(async () => {
    await setLanguage(lang);
  });
}

/** Öffnet den Bibliotheksdialog und wartet auf die Liste. */
export async function openLibrary(): Promise<HTMLElement> {
  act(() => openQuestionLibrary());
  render(<QuestionLibraryDialog />);
  await waitFor(() => expect(document.querySelector('tr[data-question-id="page-type"]')).not.toBeNull());
  return libraryDialog();
}

export function libraryDialog(): HTMLElement {
  const el = document.querySelector("[data-ai-question-library]");
  if (!el) throw new Error("Bibliotheksdialog nicht offen");
  return (el.closest("[role=dialog]") as HTMLElement | null) ?? (el as HTMLElement);
}

export function rowOf(id: string): HTMLElement {
  const el = document.querySelector(`tr[data-question-id="${id}"]`);
  if (!el) throw new Error(`keine Zeile ${id}`);
  return el as HTMLElement;
}

export async function userTab(name: "User" | "Benutzer" = "User") {
  fireEvent.click(within(libraryDialog()).getByRole("tab", { name }));
  await waitFor(() => expect(document.querySelector('tr[data-question-id="alpha"]')).not.toBeNull());
}

export function editorDialog(): HTMLElement {
  const el = document.querySelector("[data-ai-question-editor]");
  if (!el) throw new Error("Editor nicht offen");
  return (el.closest("[role=dialog]") as HTMLElement | null) ?? (el as HTMLElement);
}

/** Bereich „Geltungsbereich“ des Editors (Feld, an dem der Segment-Hinweis steht), mit Beschriftung in der UI-Sprache. */
export function scopeOf(editor: HTMLElement, label: string): HTMLElement {
  const el = editor.querySelector("[data-ai-question-scope]") as HTMLElement | null;
  if (!el) throw new Error("kein Geltungsbereich im Editor");
  expect(el.getAttribute("aria-label") ?? el.textContent).toContain(label);
  return el;
}

export function button(scope: HTMLElement, name: string | RegExp): HTMLElement {
  const all = within(scope).getAllByRole("button", { name });
  return all[all.length - 1]!;
}
