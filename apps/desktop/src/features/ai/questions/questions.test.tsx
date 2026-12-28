// M4-D06: Bibliotheksdialog und Fragen-Editor (08 AI-030, AI-031 samt Nachträgen 28./29.11.2026) gegen einen Mock-Kern.
// Fixture: Antworten in der Form von `crates/os-app/src/dto/ai_questions.rs` mit den Fragen aus
// `tests/fixtures/ai/questions-ui/` (product-page, blog-tone, image-alt) und den Systemfragen page-type/soft-404.
import { StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { setAiPreview } from "../preview";
import type { QuestionRow, QuestionsView, SaveResult } from "./api";
import { openQuestionLibrary, QuestionLibraryDialog, useQuestionLibrary } from "./LibraryDialog";
import { QuestionsSection } from "./QuestionsSection";

const SHADOWED_DE = "Profileintrag mit der Kennung einer Systemfrage wird nicht verwendet; es gilt die Systemfrage";
const SHADOWED_EN = "Profile entry with the id of a system question is not used; the system question applies";

const base = (over: Partial<QuestionRow>): QuestionRow => ({
  id: "x", name: "X", version: "1.0.0", type: "predicate", subject: "page", origin: "user", active: false, state: "ok",
  segment: null, template: false, notices: [], errors: [], definition: {}, ...over,
});

const PAGE_TYPE = base({
  id: "page-type", name: "AI Page Type", type: "choice", origin: "system", active: true,
  notices: [{ kind: "profile-entry-shadowed", de: SHADOWED_DE, en: SHADOWED_EN }],
  definition: { id: "page-type", version: "1.0.0", name: "AI Page Type", type: "choice" },
});
const SOFT_404 = base({ id: "soft-404", name: "Soft 404", origin: "system", definition: { id: "soft-404", version: "1.0.0", name: "Soft 404" } });
const PRODUCT = base({
  id: "product-page", name: "Product Page", version: "1.2.0", active: false,
  definition: { id: "product-page", version: "1.2.0", name: "Product Page", type: "predicate", instructions: "The page presents one single product that can be bought.", subject: "page", inputs: ["url", { field: "title", required: true }, "h1"] },
});
const BLOG = base({ id: "blog-tone", name: "Blog Tone", type: "choice", segment: "Blog", definition: { id: "blog-tone", scope: { segment: "Blog" } } });
const IMAGE = base({ id: "image-alt", name: "Alt Text Matches", subject: "image", state: "image", notices: [{ kind: "image-unsupported", de: "Bildfragen werden in dieser Version nicht unterstützt", en: "Image questions are not supported in this version" }] });

const VIEW: QuestionsView = {
  system: [PAGE_TYPE, SOFT_404],
  user: [PRODUCT, BLOG, IMAGE],
  active: ["page-type"],
  segments: ["Blog"],
  storedVersions: { "product-page": ["1.1.0"] },
};

let core: MockCore;
beforeEach(async () => {
  core = new MockCore();
  setClient(createClient(core.transport("questions-d06")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  core.handlers.set("ai.questionsList", () => structuredClone(VIEW));
  useQuestionLibrary.setState({ open: false, onChanged: null });
  await act(async () => {
    await setAiPreview(true);
  });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  useQuestionLibrary.setState({ open: false, onChanged: null });
  await act(async () => {
    await setLanguage("en");
  });
});

function args(name: string): unknown[] {
  return core.calls.filter((c) => c.cmd === name).map((c) => c.args);
}

async function openLibrary(onChanged: (() => void) | null = null) {
  // StrictMode wie die App im Entwicklungsmodus (Effekte laufen zweimal; die Liste muss trotzdem erscheinen).
  render(<StrictMode><QuestionLibraryDialog /></StrictMode>);
  act(() => openQuestionLibrary(onChanged));
  const dialog = await screen.findByRole("dialog", { name: "Question library" });
  await within(dialog).findByText("AI Page Type");
  return dialog;
}

const rowOf = (id: string) => document.querySelector<HTMLElement>(`tr[data-question-id="${id}"]`)!;

describe("Bibliotheksdialog", () => {
  // spec: AI-031 [M4]
  it("Reiter System und Benutzer mit Herkunft, Version und aktiv; Systemfragen schreibgeschützt, eigene löschbar", async () => {
    const dialog = await openLibrary();
    expect(within(dialog).getAllByRole("tab").map((t) => t.textContent)).toEqual(["System", "User"]);
    const pt = rowOf("page-type");
    expect(pt.dataset.origin).toBe("system");
    expect(within(pt).getByText("1.0.0")).toBeInTheDocument();
    expect(within(pt).getByText(/read-only/)).toBeInTheDocument();
    expect(within(pt).getByRole("checkbox", { name: "AI Page Type active" })).toBeChecked();
    expect(within(pt).queryByRole("button", { name: "Delete" })).toBeNull();
    fireEvent.click(within(dialog).getByRole("tab", { name: "User" }));
    const pp = rowOf("product-page");
    expect(within(pp).getByText("1.2.0")).toBeInTheDocument();
    expect(within(pp).getByRole("checkbox", { name: "Product Page active" })).not.toBeChecked();
    expect(within(pp).getByRole("button", { name: "Delete" })).toBeInTheDocument();
  });

  // spec: AI-031 [M4]
  // Kriterium (4): Aktivieren schreibt über `ai.questionsActivate`; danach wird der Entwurf abgeglichen und die Liste neu gelesen.
  it("Aktivieren und Deaktivieren gehen an den Kern; der Beobachter erfährt jede bestätigte Änderung", async () => {
    core.handlers.set("ai.questionsActivate", (a) => ({ ok: true, errors: [], active: ["page-type", (a as { id: string }).id] }));
    const changed = vi.fn();
    const dialog = await openLibrary(changed);
    fireEvent.click(within(dialog).getByRole("tab", { name: "User" }));
    fireEvent.click(within(rowOf("product-page")).getByRole("checkbox", { name: "Product Page active" }));
    await waitFor(() => expect(args("ai.questionsActivate")).toEqual([{ id: "product-page", active: true }]));
    await waitFor(() => expect(changed).toHaveBeenCalledTimes(1));
    fireEvent.click(within(dialog).getByRole("tab", { name: "System" }));
    fireEvent.click(within(rowOf("page-type")).getByRole("checkbox", { name: "AI Page Type active" }));
    await waitFor(() => expect(args("ai.questionsActivate")).toContainEqual({ id: "page-type", active: false }));
  });

  // spec: AI-030 [M4]
  // Bildfragen sind in 1.1 nicht wählbar (08 AI-030, Nachtrag 28.11.2026): die Zeile trägt den Hinweis, das Kästchen ist gesperrt.
  it("Bildfrage im Profil: Hinweis, nicht aktivierbar", async () => {
    const dialog = await openLibrary();
    fireEvent.click(within(dialog).getByRole("tab", { name: "User" }));
    const row = rowOf("image-alt");
    expect(within(row).getByText("Image questions are not supported in this version")).toBeInTheDocument();
    expect(within(row).getByRole("checkbox", { name: "Alt Text Matches active" })).toBeDisabled();
  });

  // spec: AI-030 [M4]
  // Kriterium (7): Hinweis in der Zeile einer Frage mit Segment-Bereich, de und en (08 AI-020, Nachtrag 28.11.2026).
  it("Segment-Hinweis in der Zeile, de und en", async () => {
    let dialog = await openLibrary();
    fireEvent.click(within(dialog).getByRole("tab", { name: "User" }));
    expect(rowOf("blog-tone").querySelector("[data-ai-segment-hint]")!.textContent).toBe("Segment: Blog – Questions limited to a segment run after the crawl (Start AI analysis).");
    expect(rowOf("product-page").querySelector("[data-ai-segment-hint]")).toBeNull();
    cleanup();
    await act(async () => {
      await setLanguage("de");
    });
    render(<QuestionLibraryDialog />);
    act(() => openQuestionLibrary());
    dialog = await screen.findByRole("dialog", { name: "Fragenbibliothek" });
    await within(dialog).findByText("AI Page Type");
    fireEvent.click(within(dialog).getByRole("tab", { name: "Benutzer" }));
    expect(rowOf("blog-tone").querySelector("[data-ai-segment-hint]")!.textContent).toBe("Segment „Blog“ – Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten).");
  });

  // spec: AI-031 [M4]
  // Auflage D06 (K4-95): Hinweis „Profileintrag nicht verwendet“ an der Frage, Wortlaut aus den `notices` des Kerns, de und en.
  it("Hinweis „Profileintrag nicht verwendet“ an der Systemfrage, de und en", async () => {
    await openLibrary();
    expect(rowOf("page-type").querySelector('[data-ai-notice="profile-entry-shadowed"]')!.textContent).toBe(SHADOWED_EN);
    cleanup();
    await act(async () => {
      await setLanguage("de");
    });
    render(<QuestionLibraryDialog />);
    act(() => openQuestionLibrary());
    await screen.findByRole("dialog", { name: "Fragenbibliothek" });
    await screen.findByText("AI Page Type");
    expect(rowOf("page-type").querySelector('[data-ai-notice="profile-entry-shadowed"]')!.textContent).toBe(SHADOWED_DE);
  });

  // spec: AI-031 [M4]
  // Kriterium (3): „Bearbeiten“ einer Systemfrage legt die Benutzerkopie `-custom` an und öffnet sie im Editor.
  it("Bearbeiten einer Systemfrage öffnet die Benutzerkopie im Editor", async () => {
    const custom = base({ id: "soft-404-custom", name: "Soft 404 (custom)", definition: { id: "soft-404-custom", name: "Soft 404 (custom)" } });
    core.handlers.set("ai.questionsEditCopy", () => {
      core.handlers.set("ai.questionsList", () => ({ ...structuredClone(VIEW), user: [...VIEW.user, custom] }));
      return { id: "soft-404-custom", created: true };
    });
    core.handlers.set("ai.questionsSave", () => ({ ok: true, saved: false, id: "soft-404-custom", version: "1.0.0", errors: [], warnings: [] }));
    const dialog = await openLibrary();
    fireEvent.click(within(rowOf("soft-404")).getByRole("button", { name: "Edit" }));
    const editor = await screen.findByRole("dialog", { name: "Edit question: Soft 404 (custom)" });
    fireEvent.click(within(editor).getByRole("tab", { name: "JSON" }));
    expect((within(editor).getByRole("textbox", { name: "Question file (JSON)" }) as HTMLTextAreaElement).value).toContain('"soft-404-custom"');
    expect(args("ai.questionsEditCopy")).toEqual([{ id: "soft-404" }]);
    expect(within(dialog).getByText("User copy created: soft-404-custom. System questions are read-only.")).toBeInTheDocument();
  });

  // spec: AI-031 [M4]
  // Kriterium (2): Import mit gleicher `id` und anderer Definition fragt „Ersetzen / als Kopie speichern“.
  it("Importkonflikt fragt Ersetzen / Als Kopie speichern; „Als Kopie“ geht mit `choice = copy` an den Kern", async () => {
    core.handlers.set("ai.questionsImport", (a) => {
      const choice = (a as { choice?: string }).choice;
      if (!choice) return { state: "conflict", id: "product-page", origin: "user", canReplace: true, changes: [{ field: "instructions", old: "a", new: "b" }], errors: [] };
      return { state: "copied", id: "product-page-copy", origin: null, canReplace: false, changes: [], errors: [] };
    });
    const dialog = await openLibrary();
    fireEvent.click(within(dialog).getByRole("button", { name: "Import …" }));
    const imp = await screen.findByRole("dialog", { name: "Import question" });
    fireEvent.change(within(imp).getByRole("textbox", { name: "Content of the question file (JSON)" }), { target: { value: '{"id":"product-page"}' } });
    fireEvent.click(within(imp).getByRole("button", { name: "Import" }));
    const conflict = await screen.findByRole("dialog", { name: "Question already exists" });
    expect(within(conflict).getByText("instructions")).toBeInTheDocument();
    expect(within(conflict).getByRole("button", { name: "Replace" })).toBeInTheDocument();
    fireEvent.click(within(conflict).getByRole("button", { name: "Save as copy" }));
    await waitFor(() => expect(args("ai.questionsImport")).toEqual([{ text: '{"id":"product-page"}' }, { text: '{"id":"product-page"}', choice: "copy" }]));
    expect(await within(dialog).findByText("Saved as copy: product-page-copy")).toBeInTheDocument();
  });

  // spec: AI-030 [M4]
  // Kriterium (6): Import einer Bildfrage → Fehler mit Feldangabe `subject` und dem Hinweis (de), nichts importiert.
  it("Import einer Bildfrage zeigt den Fehler mit Feldangabe, deutsch", async () => {
    await act(async () => {
      await setLanguage("de");
    });
    core.handlers.set("ai.questionsImport", () => ({
      state: "invalid", id: null, origin: null, canReplace: false, changes: [],
      errors: [{ field: "/subject", message: "Image questions are not supported in this version", messageDe: "Bildfragen werden in dieser Version nicht unterstützt", code: "image" }],
    }));
    render(<QuestionLibraryDialog />);
    act(() => openQuestionLibrary());
    const dialog = await screen.findByRole("dialog", { name: "Fragenbibliothek" });
    fireEvent.click(await within(dialog).findByRole("button", { name: "Importieren …" }));
    const imp = await screen.findByRole("dialog", { name: "Frage importieren" });
    fireEvent.change(within(imp).getByRole("textbox", { name: "Inhalt der Fragendatei (JSON)" }), { target: { value: "{}" } });
    fireEvent.click(within(imp).getByRole("button", { name: "Importieren" }));
    const err = await within(imp).findByText("Feld /subject: Bildfragen werden in dieser Version nicht unterstützt");
    expect(err.closest("[data-field]")!.getAttribute("data-field")).toBe("/subject");
  });

  // spec: AI-031 [M4]
  // Kriterium (5): Versionsvergleich zeigt die geänderten Felder (hier gegen die im Crawl gespeicherte Version 1.1.0).
  it("Versionsvergleich zeigt die geänderten Felder", async () => {
    core.handlers.set("ai.questionsDiff", () => ({
      a: { id: "product-page", version: "1.1.0", source: "stored" }, b: { id: "product-page", version: "1.2.0", source: "current" },
      changes: [{ field: "instructions", old: "Old text.", new: "New text." }, { field: "version", old: "1.1.0", new: "1.2.0" }],
    }));
    const dialog = await openLibrary();
    fireEvent.click(within(dialog).getByRole("tab", { name: "User" }));
    fireEvent.click(within(rowOf("product-page")).getByRole("button", { name: "Compare versions" }));
    const diff = await screen.findByRole("dialog", { name: "Version comparison: Product Page" });
    const table = await within(diff).findByRole("table");
    expect(within(table).getAllByRole("rowheader").map((h) => h.textContent)).toEqual(["instructions", "version"]);
    expect(within(table).getByText("Old text.")).toBeInTheDocument();
    expect(args("ai.questionsDiff")[0]).toEqual({ a: { id: "product-page", version: "1.1.0" }, b: { id: "product-page" } });
  });

  // spec: AI-031 [M4]
  // 05 UI-125 (Nachtrag 29.11.2026): Schließen wartet auf eine bestätigte, noch laufende Bedienung; sie geht nicht verloren.
  it("Schließen wartet auf die laufende Aktivierung", async () => {
    let release: (v: unknown) => void = () => undefined;
    core.handlers.set("ai.questionsActivate", () => new Promise((resolve) => (release = resolve)));
    const changed = vi.fn();
    const dialog = await openLibrary(changed);
    fireEvent.click(within(rowOf("soft-404")).getByRole("checkbox", { name: "Soft 404 active" }));
    await waitFor(() => expect(args("ai.questionsActivate")).toHaveLength(1));
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getByRole("dialog", { name: "Question library" })).toBeInTheDocument();
    await act(async () => {
      release({ ok: true, errors: [], active: ["page-type", "soft-404"] });
    });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Question library" })).toBeNull());
    expect(changed).toHaveBeenCalled();
  });
});

describe("Fragen-Editor (JSON-Ansicht)", () => {
  // spec: AI-030 [M4]
  // Kriterium (1): Fehler mit Feldangabe aus der Live-Prüfung; „Speichern“ speichert ohne Freigabe des Kerns nichts.
  it("zeigt die Fehler des Kerns mit Feldangabe und schließt bei abgelehntem Speichern nicht", async () => {
    const invalid: SaveResult = { ok: false, saved: false, id: null, version: null, warnings: [], errors: [{ field: "/id", message: 'id "Product-Page" must match ^[a-z][a-z0-9-]{0,47}$' }, { field: "/inputs/1", message: "duplicate input field title" }] };
    core.handlers.set("ai.questionsSave", () => invalid);
    const dialog = await openLibrary();
    fireEvent.click(within(dialog).getByRole("button", { name: "New question …" }));
    const editor = await screen.findByRole("dialog", { name: "New question" });
    fireEvent.click(within(editor).getByRole("tab", { name: "JSON" }));
    const area = within(editor).getByRole("textbox", { name: "Question file (JSON)" });
    fireEvent.change(area, { target: { value: '{"id":"Product-Page"}' } });
    expect(await within(editor).findByText('Field /id: id "Product-Page" must match ^[a-z][a-z0-9-]{0,47}$')).toBeInTheDocument();
    expect(within(editor).getByText("Field /inputs/1: duplicate input field title")).toBeInTheDocument();
    expect(area).toHaveAttribute("aria-invalid", "true");
    const live = args("ai.questionsSave") as { dryRun?: boolean }[];
    expect(live.every((a) => a.dryRun === true)).toBe(true);
    fireEvent.click(within(editor).getByRole("button", { name: "Save" }));
    await waitFor(() => expect((args("ai.questionsSave") as { dryRun?: boolean }[]).some((a) => !a.dryRun)).toBe(true));
    expect(screen.getByRole("dialog", { name: "New question" })).toBeInTheDocument();
  });

  // spec: AI-030 [M4]
  // Kriterium (7): Hinweis am Feld „Geltungsbereich“ des Editors bei einem Segment; Warnung bei nicht exakt passendem Segment.
  it("Segment-Hinweis am Geltungsbereich und Warnung beim Segmentnamen", async () => {
    core.handlers.set("ai.questionsSave", () => ({ ok: true, saved: false, id: "blog-tone", version: "1.0.0", errors: [], warnings: [{ field: "/scope/segment", kind: "segment-unknown", segment: "blog", similar: "Blog" }] }));
    const dialog = await openLibrary();
    fireEvent.click(within(dialog).getByRole("tab", { name: "User" }));
    fireEvent.click(within(rowOf("blog-tone")).getByRole("button", { name: "Edit" }));
    const editor = await screen.findByRole("dialog", { name: "Edit question: Blog Tone" });
    const scope = within(editor).getByRole("region", { name: "Scope" });
    expect(within(scope).getByRole("note").textContent).toBe("Questions limited to a segment run after the crawl (Start AI analysis).");
    expect(await within(editor).findByText(/does not exactly match a segment of the profile \(perhaps you mean "Blog"\)/)).toBeInTheDocument();
  });

  // spec: AI-031 [M4]
  // Speichern mit Versionsregel des Kerns: die Rückmeldung nennt die neue Version, der Dialog meldet das Speichern.
  it("Speichern schließt den Editor und meldet die Version", async () => {
    core.handlers.set("ai.questionsSave", (a) => ({ ok: true, saved: !(a as { dryRun?: boolean }).dryRun, id: "product-page", version: "1.3.0", errors: [], warnings: [] }));
    const changed = vi.fn();
    const dialog = await openLibrary(changed);
    fireEvent.click(within(dialog).getByRole("tab", { name: "User" }));
    fireEvent.click(within(rowOf("product-page")).getByRole("button", { name: "Edit" }));
    const editor = await screen.findByRole("dialog", { name: "Edit question: Product Page" });
    expect(await within(editor).findByText("Valid. Version after saving: 1.3.0")).toBeInTheDocument();
    fireEvent.click(within(editor).getByRole("button", { name: "Save" }));
    expect(await within(dialog).findByText("Question saved: product-page (1.3.0)")).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Edit question: Product Page" })).toBeNull();
    expect((args("ai.questionsSave") as { previousId?: string }[]).at(-1)!.previousId).toBe("product-page");
    expect(changed).toHaveBeenCalled();
  });
});

describe("Schalter „KI (Vorschau)“", () => {
  // spec: UI-004 [M4]
  // spec: AI-031 [M4]
  // Kriterium (8) (05 UI-004, Nachtrag K4-89): Schalter aus → keine Fragen-Oberfläche, auch ein offener Dialog verschwindet.
  it("ohne Schalter weder Abschnitt noch Dialog; Ausschalten bei offenem Dialog blendet ihn aus", async () => {
    const draft = { get: () => [], set: vi.fn() };
    render(<ConfigProvider value={{ draft } as unknown as ConfigContextValue}><QuestionsSection /></ConfigProvider>);
    expect(await screen.findByRole("button", { name: "Open question library …" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Open question library …" }));
    expect(await screen.findByRole("dialog", { name: "Question library" })).toBeInTheDocument();
    await act(async () => {
      await setAiPreview(false);
    });
    expect(screen.queryByRole("dialog", { name: "Question library" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Open question library …" })).toBeNull();
    expect(document.querySelector("[data-ai-questions-section]")).toBeNull();
    act(() => openQuestionLibrary());
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  // spec: AI-031 [M4]
  // Nach einer bestätigten Änderung gleicht der Abschnitt `ai.questions`/`ai.active_questions` des Entwurfs ab, damit „OK“ des
  // Konfigurationsdialogs sie nicht mit dem älteren Entwurf überschreibt.
  it("gleicht den Konfigurationsentwurf nach einer Änderung ab", async () => {
    core.handlers.set("config.get", () => ({ config: { ai: { enabled: true, questions: [{ id: "product-page" }], active_questions: ["page-type", "product-page"] } } }));
    core.handlers.set("ai.questionsActivate", () => ({ ok: true, errors: [], active: ["page-type", "soft-404"] }));
    const values: Record<string, unknown> = { "ai.questions": [], "ai.active_questions": ["page-type"], "ai.enabled": false };
    const set = vi.fn((p: string, v: unknown) => void (values[p] = v));
    const draft = { get: (p: string) => values[p], set };
    render(<ConfigProvider value={{ draft } as unknown as ConfigContextValue}><QuestionsSection /></ConfigProvider>);
    fireEvent.click(await screen.findByRole("button", { name: "Open question library …" }));
    const dialog = await screen.findByRole("dialog", { name: "Question library" });
    await within(dialog).findByText("Soft 404");
    fireEvent.click(within(rowOf("soft-404")).getByRole("checkbox", { name: "Soft 404 active" }));
    await waitFor(() => expect(set).toHaveBeenCalledWith("ai.active_questions", ["page-type", "product-page"]));
    expect(set).toHaveBeenCalledWith("ai.questions", [{ id: "product-page" }]);
    // K4-98 (08 AI-031, Nachtrag 30.11.2026): der Entwurf behält nach dem Aktivieren kein `ai.enabled = false`.
    expect(set).toHaveBeenCalledWith("ai.enabled", true);
  });
});
