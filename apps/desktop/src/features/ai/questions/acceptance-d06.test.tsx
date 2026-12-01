// Unabhängige Abnahme M4-D06 (Fragen-Oberfläche, Etappe a), Dialogverhalten, nur aus der Spec abgeleitet: 08 AI-030/AI-031 mit
// Nachträgen (Bildfragen 28.11.2026, Segment-Bereich aus AI-020 Nachtrag 28.11.2026, K4-63/K4-95), 05 UI-004 (Schalter „KI
// (Vorschau)“ aus = nichts von der KI sichtbar, K4-89), UI-125 (Schließen verliert nichts) und die Kriterien (1)–(8) aus
// docs/plan/M4-packages.json (M4-D06). Der Kern ist durch MockCore-Handler mit festen Antworten ersetzt; geprüft wird, was die
// Oberfläche aus den Antworten macht und welche Commands sie sendet. Das Verhalten der Commands prüft
// crates/os-app/tests/acceptance_d06_commands.rs gegen den echten Kern.
// acceptance: independent
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { loadFtlFiles, setLanguage } from "../../../i18n";
import { checkCatalog } from "../../../i18n/check";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { setAiPreview } from "../preview";
import type { QuestionRow, QuestionsView } from "./api";
import { openQuestionLibrary, QuestionLibraryDialog, useQuestionLibrary } from "./LibraryDialog";
import { QuestionsSection } from "./QuestionsSection";

/** Hinweis zu Fragen mit Segment-Bereich (08 AI-020, Nachtrag 28.11.2026, N01 E19). */
const HINT_DE = "Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten).";
const HINT_EN = "Questions limited to a segment run after the crawl (Start AI analysis).";
/** Bildfragen (08 AI-030, Nachtrag 28.11.2026, Auslegung (a)). */
const IMAGE_DE = "Bildfragen werden in dieser Version nicht unterstützt";
const IMAGE_EN = "Image questions are not supported in this version";

function q(id: string, name: string, origin: "system" | "user", extra: Partial<QuestionRow> = {}): QuestionRow {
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

let core: MockCore;
let view: QuestionsView;

function freshView(): QuestionsView {
  return {
    system: [q("page-type", "AI Page Type", "system"), q("soft-404", "AI Soft 404", "system")],
    user: [q("alpha", "Alpha Check", "user"), q("blog-tone", "Blog Tone", "user", { segment: "Blog" })],
    active: [],
    segments: ["Blog"],
    storedVersions: {},
  };
}

const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);
const aiCalls = () => core.calls.filter((c) => c.cmd.startsWith("ai."));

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

async function previewOn() {
  await act(async () => {
    await setAiPreview(true);
  });
}

async function language(lang: "de" | "en") {
  await act(async () => {
    await setLanguage(lang);
  });
}

/** Öffnet den Bibliotheksdialog und wartet auf die Liste. */
async function openLibrary(): Promise<HTMLElement> {
  act(() => openQuestionLibrary());
  render(<QuestionLibraryDialog />);
  await waitFor(() => expect(document.querySelector('tr[data-question-id="page-type"]')).not.toBeNull());
  return libraryDialog();
}

function libraryDialog(): HTMLElement {
  const el = document.querySelector("[data-ai-question-library]");
  if (!el) throw new Error("Bibliotheksdialog nicht offen");
  return (el.closest("[role=dialog]") as HTMLElement | null) ?? (el as HTMLElement);
}

function rowOf(id: string): HTMLElement {
  const el = document.querySelector(`tr[data-question-id="${id}"]`);
  if (!el) throw new Error(`keine Zeile ${id}`);
  return el as HTMLElement;
}

async function userTab(name: "User" | "Benutzer" = "User") {
  fireEvent.click(within(libraryDialog()).getByRole("tab", { name }));
  await waitFor(() => expect(document.querySelector('tr[data-question-id="alpha"]')).not.toBeNull());
}

function editorDialog(): HTMLElement {
  const el = document.querySelector("[data-ai-question-editor]");
  if (!el) throw new Error("Editor nicht offen");
  return (el.closest("[role=dialog]") as HTMLElement | null) ?? (el as HTMLElement);
}

/** Bereich „Geltungsbereich“ des Editors (Feld, an dem der Segment-Hinweis steht), mit Beschriftung in der UI-Sprache. */
function scopeOf(editor: HTMLElement, label: string): HTMLElement {
  const el = editor.querySelector("[data-ai-question-scope]") as HTMLElement | null;
  if (!el) throw new Error("kein Geltungsbereich im Editor");
  expect(el.getAttribute("aria-label") ?? el.textContent).toContain(label);
  return el;
}

function button(scope: HTMLElement, name: string | RegExp): HTMLElement {
  const all = within(scope).getAllByRole("button", { name });
  return all[all.length - 1]!;
}

describe("Schalter „KI (Vorschau)“ (UI-004 [M4], K4-89; Kriterium (8))", () => {
  // spec: UI-004 [M4]
  // spec: AI-031 [M4]
  // acceptance: independent
  it("aus: weder Abschnitt noch Bibliotheksdialog, kein Fragen-Command; Ausschalten bei offenem Dialog blendet ihn aus", async () => {
    const section = render(<QuestionsSection />);
    expect(section.container.innerHTML).toBe("");
    section.unmount();

    act(() => openQuestionLibrary());
    render(<QuestionLibraryDialog />);
    await act(async () => {
      await new Promise((r) => setTimeout(r, 50));
    });
    expect(document.querySelector("[data-ai-question-library]")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(aiCalls()).toEqual([]);

    await previewOn();
    await waitFor(() => expect(document.querySelector("[data-ai-question-library]")).not.toBeNull());
    await act(async () => {
      await setAiPreview(false);
    });
    await waitFor(() => expect(document.querySelector("[data-ai-question-library]")).toBeNull());
    expect(screen.queryByText(/question library/i)).toBeNull();
  });
});

describe("Bibliotheksdialog (AI-031 [M4])", () => {
  // spec: AI-031 [M4]
  // spec: AI-030 [M4]
  // acceptance: independent
  it("Kriterium (7): Hinweis in der Zeile einer Frage mit Segment-Bereich, de und en; nicht bei Fragen ohne Segment", async () => {
    await previewOn();
    await openLibrary();
    expect(rowOf("page-type").textContent).not.toContain(HINT_EN);
    await userTab();
    expect(rowOf("blog-tone").textContent).toContain(HINT_EN);
    expect(rowOf("alpha").textContent).not.toContain(HINT_EN);
    await language("de");
    await waitFor(() => expect(rowOf("blog-tone").textContent).toContain(HINT_DE));
    expect(rowOf("alpha").textContent).not.toContain(HINT_DE);
  });

  // spec: AI-031 [M4]
  // acceptance: independent
  it("Kriterium (3): Systemfrage schreibgeschützt – kein Löschen; „Bearbeiten“ legt die Kopie an und öffnet sie, die Systemfrage wird nicht gespeichert", async () => {
    core.handlers.set("ai.questionsEditCopy", (a) => {
      const { id } = a as { id: string };
      const sys = view.system.find((r) => r.id === id)!;
      view.user.push(q(`${id}-custom`, `${sys.name} (custom)`, "user"));
      return { id: `${id}-custom`, created: true };
    });
    await previewOn();
    await openLibrary();
    expect(within(rowOf("page-type")).queryByRole("button", { name: "Delete" })).toBeNull();
    fireEvent.click(within(rowOf("page-type")).getByRole("button", { name: "Edit" }));
    await waitFor(() => expect(document.querySelector("[data-ai-question-editor]")).not.toBeNull());
    expect(calls("ai.questionsEditCopy").map((c) => c.args)).toEqual([{ id: "page-type" }]);
    const editor = editorDialog();
    expect(editor.textContent).toContain("AI Page Type (custom)");
    const area = within(editor).getByRole("textbox") as HTMLTextAreaElement;
    expect(area.value).toContain('"page-type-custom"');
    expect(calls("ai.questionsSave").filter((c) => !(c.args as { dryRun?: boolean }).dryRun)).toEqual([]);
    fireEvent.click(button(editor, "Cancel"));
    await waitFor(() => expect(document.querySelector("[data-ai-question-editor]")).toBeNull());
    await userTab();
    expect(within(rowOf("alpha")).getByRole("button", { name: "Delete" })).toBeTruthy();
    expect(within(rowOf("page-type-custom")).getByRole("button", { name: "Delete" })).toBeTruthy();
  });

  // spec: AI-031 [M4]
  // acceptance: independent
  it("Kriterium (4), erste Hälfte: das Kästchen „aktiv“ sendet Aktivieren/Deaktivieren für genau diese Frage", async () => {
    await previewOn();
    await openLibrary();
    fireEvent.click(within(rowOf("page-type")).getByRole("checkbox"));
    await waitFor(() => expect(calls("ai.questionsActivate")).toHaveLength(1));
    expect(calls("ai.questionsActivate")[0]!.args).toEqual({ id: "page-type", active: true });
    await waitFor(() => expect((within(rowOf("page-type")).getByRole("checkbox") as HTMLInputElement).checked).toBe(true));
    fireEvent.click(within(rowOf("page-type")).getByRole("checkbox"));
    await waitFor(() => expect(calls("ai.questionsActivate")).toHaveLength(2));
    expect(calls("ai.questionsActivate")[1]!.args).toEqual({ id: "page-type", active: false });
  });

  // spec: AI-031 [M4]
  // spec: AI-030 [M4]
  // acceptance: independent
  it("Kriterium (4): abgelehntes Aktivieren (doppelter Name) zeigt den Fehler mit Feldangabe, das Kästchen bleibt aus", async () => {
    core.handlers.set("ai.questionsActivate", () => ({
      ok: false,
      errors: [{ field: "/name", message: "name is already used by an active question", code: "name-taken" }],
      active: [],
    }));
    await previewOn();
    await openLibrary();
    await userTab();
    fireEvent.click(within(rowOf("alpha")).getByRole("checkbox"));
    await waitFor(() => expect(libraryDialog().querySelector('[data-field="/name"]')).not.toBeNull());
    expect(libraryDialog().querySelector('[data-field="/name"]')!.textContent).toContain("/name");
    expect((within(rowOf("alpha")).getByRole("checkbox") as HTMLInputElement).checked).toBe(false);
  });

  // spec: AI-031 [M4]
  // acceptance: independent
  it("Kriterium (5): Versionsvergleich zeigt die geänderten Felder mit altem und neuem Wert", async () => {
    view.storedVersions = { alpha: ["1.1.0"] };
    core.handlers.set("ai.questionsDiff", () => ({
      a: { id: "alpha", version: "1.1.0", source: "stored" },
      b: { id: "alpha", version: "1.2.0", source: "current" },
      changes: [{ field: "/instructions", old: "Old text of the question.", new: "New text of the question." }],
    }));
    await previewOn();
    await openLibrary();
    await userTab();
    fireEvent.click(within(rowOf("alpha")).getByRole("button", { name: "Compare versions" }));
    const diff = await waitFor(() => {
      const el = document.querySelector("[data-ai-diff]");
      expect(el?.querySelector('[data-field="/instructions"]')).not.toBeNull();
      return el as HTMLElement;
    });
    const line = diff.querySelector('[data-field="/instructions"]')!;
    expect(line.textContent).toContain("Old text of the question.");
    expect(line.textContent).toContain("New text of the question.");
    expect(diff.textContent).toContain("1.1.0");
    expect(diff.textContent).toContain("1.2.0");
    expect(calls("ai.questionsDiff")).toHaveLength(1);
  });
});

describe("Fragen-Editor, JSON-Ansicht (AI-030 [M4])", () => {
  // spec: AI-030 [M4]
  // acceptance: independent
  it("Kriterium (7): Hinweis am Feld „Geltungsbereich“ bei Segment, de und en; erscheint live beim Eintragen eines Segments", async () => {
    await previewOn();
    await language("de");
    await openLibrary();
    await userTab("Benutzer");
    fireEvent.click(within(rowOf("blog-tone")).getByRole("button", { name: "Bearbeiten" }));
    await waitFor(() => expect(document.querySelector("[data-ai-question-editor]")).not.toBeNull());
    expect(scopeOf(editorDialog(), "Geltungsbereich").textContent).toContain(HINT_DE);
    fireEvent.click(button(editorDialog(), "Abbrechen"));
    await waitFor(() => expect(document.querySelector("[data-ai-question-editor]")).toBeNull());

    await language("en");
    fireEvent.click(within(rowOf("alpha")).getByRole("button", { name: "Edit" }));
    await waitFor(() => expect(document.querySelector("[data-ai-question-editor]")).not.toBeNull());
    const scope = () => scopeOf(editorDialog(), "Scope");
    expect(scope().textContent).not.toContain(HINT_EN);
    const area = within(editorDialog()).getByRole("textbox") as HTMLTextAreaElement;
    const def = JSON.parse(area.value) as Record<string, unknown>;
    fireEvent.change(area, { target: { value: JSON.stringify({ ...def, scope: { segment: "Blog" } }, null, 2) } });
    await waitFor(() => expect(scope().textContent).toContain(HINT_EN));
  });

  // spec: AI-030 [M4]
  // acceptance: independent
  it("Kriterium (1): ungültige Frage – Live-Prüfung und Speichern zeigen den Fehler mit Feldangabe, der Editor bleibt offen", async () => {
    core.handlers.set("ai.questionsSave", () => ({
      ok: false,
      saved: false,
      id: null,
      version: null,
      errors: [{ field: "/id", message: 'id must match "^[a-z][a-z0-9-]{0,47}$"' }],
      warnings: [],
    }));
    await previewOn();
    await openLibrary();
    fireEvent.click(button(libraryDialog(), "New question …"));
    await waitFor(() => expect(document.querySelector("[data-ai-question-editor]")).not.toBeNull());
    const area = within(editorDialog()).getByRole("textbox") as HTMLTextAreaElement;
    const def = JSON.parse(area.value) as Record<string, unknown>;
    fireEvent.change(area, { target: { value: JSON.stringify({ ...def, id: "Product-Page" }, null, 2) } });
    await waitFor(() => expect(editorDialog().querySelector('[data-field="/id"]')).not.toBeNull());
    expect(editorDialog().querySelector('[data-field="/id"]')!.textContent).toContain("/id");
    expect(calls("ai.questionsSave").every((c) => (c.args as { dryRun?: boolean }).dryRun === true)).toBe(true);

    fireEvent.click(button(editorDialog(), "Save"));
    await waitFor(() => expect(calls("ai.questionsSave").some((c) => !(c.args as { dryRun?: boolean }).dryRun)).toBe(true));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 50));
    });
    expect(document.querySelector("[data-ai-question-editor]")).not.toBeNull();
    expect(editorDialog().querySelector('[data-field="/id"]')).not.toBeNull();
  });
});

describe("Import (AI-031 [M4], AI-030 Nachtrag 28.11.2026)", () => {
  async function importText(text: string) {
    fireEvent.click(button(libraryDialog(), /^(Import …|Importieren …)$/));
    const dlg = await waitFor(() => {
      const el = document.querySelector("[data-ai-import]");
      expect(el).not.toBeNull();
      return (el!.closest("[role=dialog]") as HTMLElement | null) ?? (el as HTMLElement);
    });
    const area = dlg.querySelector("textarea")!;
    fireEvent.change(area, { target: { value: text } });
    fireEvent.click(button(dlg, /^(Import|Importieren)$/));
  }

  // spec: AI-031 [M4]
  // acceptance: independent
  it("Kriterium (2): gleiche id, andere Definition → Rückfrage „Ersetzen / Als Kopie speichern“; „Als Kopie“ sendet die Wahl", async () => {
    core.handlers.set("ai.questionsImport", (a) => {
      const { choice } = a as { choice?: string };
      if (!choice)
        return { state: "conflict", id: "alpha", origin: "user", canReplace: true, changes: [{ field: "/instructions", old: "a", new: "b" }], errors: [] };
      return { state: choice === "copy" ? "copied" : "replaced", id: choice === "copy" ? "alpha-copy" : "alpha", origin: null, canReplace: false, changes: [], errors: [] };
    });
    await previewOn();
    await language("de");
    await openLibrary();
    const text = JSON.stringify((view.user[0]!.definition as object));
    await importText(text);
    const conflict = await waitFor(() => {
      const el = document.querySelector("[data-ai-import-conflict]");
      expect(el).not.toBeNull();
      return (el!.closest("[role=dialog]") as HTMLElement | null) ?? (el as HTMLElement);
    });
    expect(within(conflict).getByRole("button", { name: "Ersetzen" })).toBeTruthy();
    expect(conflict.querySelector('[data-field="/instructions"]')).not.toBeNull();
    expect(calls("ai.questionsImport")).toHaveLength(1);
    fireEvent.click(within(conflict).getByRole("button", { name: "Als Kopie speichern" }));
    await waitFor(() => expect(calls("ai.questionsImport")).toHaveLength(2));
    expect(calls("ai.questionsImport")[1]!.args).toEqual({ text, choice: "copy" });
    await waitFor(() => expect(document.querySelector("[data-ai-import-conflict]")).toBeNull());
  });

  // spec: AI-031 [M4]
  // acceptance: independent
  it("Konflikt mit einer Systemfrage: kein „Ersetzen“ (schreibgeschützt), nur „Als Kopie speichern“", async () => {
    core.handlers.set("ai.questionsImport", () => ({
      state: "conflict",
      id: "page-type",
      origin: "system",
      canReplace: false,
      changes: [{ field: "/instructions", old: "a", new: "b" }],
      errors: [],
    }));
    await previewOn();
    await openLibrary();
    await importText(JSON.stringify(view.system[0]!.definition));
    const conflict = await waitFor(() => {
      const el = document.querySelector("[data-ai-import-conflict]");
      expect(el).not.toBeNull();
      return (el!.closest("[role=dialog]") as HTMLElement | null) ?? (el as HTMLElement);
    });
    expect(within(conflict).queryByRole("button", { name: "Replace" })).toBeNull();
    expect(within(conflict).getByRole("button", { name: "Save as copy" })).toBeTruthy();
  });

  // spec: AI-030 [M4]
  // acceptance: independent
  it("Kriterium (6): Import einer Bildfrage zeigt den Fehler an `subject` mit dem Hinweis de/en", async () => {
    core.handlers.set("ai.questionsImport", () => ({
      state: "invalid",
      id: null,
      origin: null,
      canReplace: false,
      changes: [],
      errors: [{ field: "/subject", message: IMAGE_EN, messageDe: IMAGE_DE, code: "image" }],
    }));
    await previewOn();
    await openLibrary();
    await importText('{"id":"image-alt","subject":"image"}');
    const invalid = await waitFor(() => {
      const el = document.querySelector("[data-ai-import-invalid]");
      expect(el).not.toBeNull();
      return el as HTMLElement;
    });
    expect(invalid.textContent).toContain("subject");
    expect(invalid.textContent).toContain(IMAGE_EN);
    await language("de");
    await waitFor(() => expect(document.querySelector("[data-ai-import-invalid]")!.textContent).toContain(IMAGE_DE));
  });
});

describe("Schließen (UI-125)", () => {
  // spec: UI-125
  // acceptance: independent
  it("Schließen direkt nach „aktiv“ wartet auf die Bestätigung des Kerns; der Command wird nicht abgebrochen", async () => {
    const gate: { release?: () => void } = {};
    core.handlers.set(
      "ai.questionsActivate",
      () =>
        new Promise((resolve) => {
          gate.release = () => resolve({ ok: true, errors: [], active: ["page-type"] });
        }),
    );
    await previewOn();
    await openLibrary();
    fireEvent.click(within(rowOf("page-type")).getByRole("checkbox"));
    await waitFor(() => expect(calls("ai.questionsActivate")).toHaveLength(1));
    fireEvent.click(button(libraryDialog(), "Close"));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 200));
    });
    expect(document.querySelector("[data-ai-question-library]")).not.toBeNull();
    await act(async () => {
      gate.release!();
    });
    await waitFor(() => expect(document.querySelector("[data-ai-question-library]")).toBeNull());
    expect(calls("ai.questionsActivate")).toHaveLength(1);
  });

  // spec: UI-125
  // acceptance: independent
  it("ohne Bestätigung schließt der Dialog spätestens nach 3 s", async () => {
    core.handlers.set("ai.questionsActivate", () => new Promise(() => {}));
    await previewOn();
    await openLibrary();
    fireEvent.click(within(rowOf("page-type")).getByRole("checkbox"));
    await waitFor(() => expect(calls("ai.questionsActivate")).toHaveLength(1));
    const t0 = Date.now();
    fireEvent.click(button(libraryDialog(), "Close"));
    await waitFor(() => expect(document.querySelector("[data-ai-question-library]")).toBeNull(), { timeout: 4500 });
    expect(Date.now() - t0).toBeLessThan(4000);
  }, 10_000);
});

const sources = import.meta.glob<string>("./*.{ts,tsx}", { query: "?raw", import: "default", eager: true });

describe("de/en", () => {
  // spec: UI-004 [M4]
  // acceptance: independent
  it("jeder Schlüssel der Fragen-Oberfläche ist in de und en vorhanden; im Code verwendete Schlüssel existieren", () => {
    const files = loadFtlFiles().filter((f) => f.feature === "features/ai/questions");
    expect(files.map((f) => f.lang).sort()).toEqual(["de", "en"]);
    expect(checkCatalog(files).problems).toEqual([]);
    const keysOf = (lang: string) =>
      new Set([...files.find((f) => f.lang === lang)!.source.matchAll(/^([a-z0-9-]+)\s*=/gm)].map((m) => m[1]!));
    const de = keysOf("de");
    const en = keysOf("en");
    const used = new Set<string>();
    for (const [path, src] of Object.entries(sources)) {
      if (path.includes(".test.")) continue;
      for (const m of src.matchAll(/\bt\(\s*"(ai-q-[a-z0-9-]+)"/g)) used.add(m[1]!);
    }
    for (const code of ["image", "read-only", "template", "name-taken", "id-taken", "duplicate"]) used.add(`ai-q-err-${code}`);
    for (const state of ["added", "replaced", "copied", "identical"]) used.add(`ai-q-import-${state}`);
    for (const type of ["predicate", "choice", "score"]) used.add(`ai-q-type-${type}`);
    expect([...used].filter((k) => !de.has(k) || !en.has(k))).toEqual([]);
  });
});
