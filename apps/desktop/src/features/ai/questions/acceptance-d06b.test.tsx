// Unabhängige Abnahme M4-D06b (Formular des Fragen-Editors), Oberfläche. Soll aus docs/spec/08-ai.md AI-030, AI-031, AI-032 und
// AI-035 mit Nachträgen, dazu zwei Festlegungen vom 27.12.2026, die nicht in der Spec stehen: Die Ausführung je Frage liegt im
// Profil (`ai.routing.<id>`), nicht in der Fragendatei; der Editor öffnet mit dem Reiter „Formular“, bei nicht darstellbarem Text
// mit der JSON-Ansicht und dem Fehler. Der Kern ist durch MockCore ersetzt; gegen den echten Kern prüfen
// crates/os-app/tests/acceptance_d06b_commands.rs und e2e/acceptance/d06b-form.spec.ts.
// acceptance: independent
import { readFileSync } from "node:fs";
import { beforeEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import type { QuestionRouting } from "./api";
import { button, calls, core, editorDialog, language, openLibrary, previewOn, q, rowOf, useD06Core, userTab, view } from "./acceptance-d06.support";

type Json = Record<string, unknown>;
type SaveArgs = { text: string; previousId?: string | null; dryRun?: boolean; routing?: QuestionRouting };

const HAIKU = { provider: "anthropic", model: "claude-haiku-5-5", endpoint: "messages" };
const LUNA_DECISIONS = { provider: "openai", model: "gpt-6-luna", endpoint: "decisions" };
const VALID = ["alt-fits", "lang-match", "page-type", "quality", "redirect-target", "soft-404", "type-title"];
const fixture = (id: string): Json => JSON.parse(readFileSync(`../../tests/fixtures/ai/decisions/questions/valid/${id}.question.json`, "utf8")) as Json;

/** Alle optionalen Teile des Formats, auch die ohne eigenes Bedienelement (`thresholds`, `issues`, `segment`). */
const FULL: Json = {
  id: "alpha",
  version: "1.2.0",
  name: "Alpha Check",
  type: "choice",
  instructions: "Pick the kind.\nLine two with „Umlaut“ ü.",
  choices: [
    { value: "shop", description: "Sells something." },
    { value: "other", description: "Anything else." },
  ],
  subject: "page",
  inputs: ["url", { field: "title", required: true }, { field: "page_text", max_chars: 8000, required: true }],
  scope: { content_types: ["html"], status_codes: [200, 404], indexable_only: false, segment: "Blog" },
  thresholds: { low_confidence_below: 0.4 },
  issues: [{ when: "other", priority: "low" }],
  segment: { prefix: "ai" },
};

useD06Core();

beforeEach(() => {
  const option = (m: typeof HAIKU) => ({ ...m, source: "catalog", capabilitiesKnown: true, assignable: true, missing: [], reasoningLevels: [], maxOutputTokens: null });
  const row = (task: string) => ({ task, models: [option(LUNA_DECISIONS), option(HAIKU)] });
  core.handlers.set("ai.settingsGet", () => ({ tasks: [row("decision"), row("decision-vision")] }));
});

/** Öffnet die Benutzerfrage `alpha` mit dieser Definition im Editor. */
async function edit(definition: unknown, routing?: QuestionRouting): Promise<void> {
  view.user = [q("alpha", "Alpha Check", "user", { definition })];
  if (routing) view.routing = { alpha: routing };
  await previewOn();
  await openLibrary();
  await userTab();
  fireEvent.click(within(rowOf("alpha")).getByRole("button", { name: /^(Edit|Bearbeiten)$/ }));
  await waitFor(() => expect(document.querySelector("[data-ai-question-editor]")).not.toBeNull());
}

const tab = (name: string) => within(editorDialog()).getByRole("tab", { name });
const show = (name: "Form" | "JSON") => {
  if (tab(name).getAttribute("aria-selected") !== "true") fireEvent.click(tab(name));
};
const area = () => within(editorDialog()).getByRole("textbox", { name: /JSON/ }) as HTMLTextAreaElement;
/** Definition laut JSON-Ansicht; danach steht wieder das Formular. */
function json(): Json {
  show("JSON");
  const def = JSON.parse(area().value) as Json;
  show("Form");
  return def;
}
function setJson(text: string): void {
  show("JSON");
  fireEvent.change(area(), { target: { value: text } });
}
const field = (name: string | RegExp) => within(editorDialog()).getByRole("textbox", { name }) as HTMLInputElement;
const type = (name: string | RegExp, value: string) => fireEvent.change(field(name), { target: { value } });
const inputRow = (name: string) => editorDialog().querySelector<HTMLElement>(`[data-ai-input="${name}"]`);
const boxes = (name: string) => within(inputRow(name)!).getAllByRole("checkbox") as HTMLInputElement[];

const select = (label: string) => within(editorDialog()).getByRole("button", { name: new RegExp(`${label}$`) });
async function choose(label: string, option: string | RegExp): Promise<void> {
  fireEvent.click(select(label));
  fireEvent.click(await screen.findByRole("option", { name: option }));
  await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
}
async function save(): Promise<SaveArgs> {
  const stored = () => calls("ai.questionsSave").map((c) => c.args as SaveArgs).filter((a) => !a.dryRun);
  const before = stored().length;
  fireEvent.click(button(editorDialog(), "Save"));
  await waitFor(() => expect(stored()).toHaveLength(before + 1));
  return stored()[before]!;
}

describe("Ansichten des Fragen-Editors", () => {
  // spec: AI-030
  // acceptance: independent
  it("öffnet mit dem Formular", async () => {
    await edit(FULL);
    expect(tab("Form")).toHaveAttribute("aria-selected", "true");
    expect(field("Name")).toHaveValue("Alpha Check");
  });

  // spec: AI-030
  // acceptance: independent
  it("nicht darstellbare Definition: öffnet mit der JSON-Ansicht und dem Fehler, der Text bleibt vollständig", async () => {
    core.handlers.set("ai.questionsSave", () => ({ ok: false, saved: false, errors: [{ field: "/inputs", message: "must be a list" }], warnings: [] }));
    const broken = { ...FULL, inputs: "title" };
    await edit(broken);
    expect(tab("JSON")).toHaveAttribute("aria-selected", "true");
    expect(JSON.parse(area().value)).toEqual(broken);
    await waitFor(() => expect(editorDialog().querySelector('[data-field="/inputs"]')).not.toBeNull());
  });

  // spec: AI-030
  // acceptance: independent
  it.each(VALID)("Fixture %s: Formular und JSON-Ansicht hin und zurück ohne Verlust", async (id) => {
    const def = fixture(id);
    await edit(def);
    show("JSON");
    const before = area().value;
    expect(JSON.parse(before)).toEqual(def);
    show("Form");
    show("JSON");
    expect(area().value).toBe(before);
  });

  // spec: AI-030
  // acceptance: independent
  it("eine Änderung im Formular ändert nur dieses Feld; Teile ohne Bedienelement bleiben und werden gespeichert", async () => {
    await edit(FULL);
    show("Form");
    type("Name", "New Name");
    expect(json()).toEqual({ ...FULL, name: "New Name" });
    expect(JSON.parse((await save()).text)).toEqual({ ...FULL, name: "New Name" });
  });

  // spec: AI-030
  // acceptance: independent
  it("eine Änderung in der JSON-Ansicht steht im Formular", async () => {
    await edit(FULL);
    setJson(JSON.stringify({ ...FULL, instructions: "Changed.", inputs: ["h1", { field: "page_text", max_chars: 1500 }] }));
    show("Form");
    expect(field("Instructions")).toHaveValue("Changed.");
    expect(boxes("h1")[0]).toBeChecked();
    expect(boxes("title")[0]).not.toBeChecked();
    expect(field(/Maximum length/)).toHaveValue("1500");
  });

  // spec: AI-030
  // acceptance: independent
  it("abgeschnittenes JSON geht beim Wechsel nicht verloren; nach der Korrektur ist das Formular wieder da", async () => {
    await edit(FULL);
    const cut = JSON.stringify(FULL).slice(0, 60);
    setJson(cut);
    show("Form");
    expect(within(editorDialog()).queryByRole("textbox", { name: "Name" })).toBeNull();
    show("JSON");
    expect(area()).toHaveValue(cut);
    setJson(JSON.stringify(FULL));
    show("Form");
    expect(field("Name")).toHaveValue("Alpha Check");
  });
});

describe("Felder des Formulars", () => {
  // spec: AI-030
  // acceptance: independent
  it("Typ: `choice` erhält Werte, `score` Stufen, `predicate` keines von beiden", async () => {
    await edit(q("alpha", "Alpha Check", "user").definition);
    show("Form");
    await choose("Type", "Choice");
    for (const [i, value] of ["yes", "no"].entries()) {
      if (!within(editorDialog()).queryByRole("textbox", { name: `Value ${i + 1}` })) fireEvent.click(button(editorDialog(), "Add value"));
      type(`Value ${i + 1}`, value);
      type(`Description ${i + 1}`, `Means ${value}.`);
    }
    expect(json()).toMatchObject({
      type: "choice",
      choices: [
        { value: "yes", description: "Means yes." },
        { value: "no", description: "Means no." },
      ],
    });
    await choose("Type", "Score");
    const score = json();
    expect(score).not.toHaveProperty("choices");
    expect(score).toHaveProperty("levels");
    await choose("Type", "Yes/no");
    const predicate = json();
    expect(predicate).not.toHaveProperty("choices");
    expect(predicate).not.toHaveProperty("levels");
  });

  // spec: AI-030
  // acceptance: independent
  it("Stufen sind geordnet: Verschieben ändert die Reihenfolge, Entfernen nur den Eintrag", async () => {
    const def = fixture("quality");
    const levels = def.levels as Json[];
    await edit(def);
    show("Form");
    fireEvent.click(button(editorDialog(), "Move entry 2 up"));
    expect(json().levels).toEqual([levels[1], levels[0], ...levels.slice(2)]);
    fireEvent.click(button(editorDialog(), "Remove entry 1"));
    expect(json()).toEqual({ ...def, levels: [levels[0], ...levels.slice(2)] });
  });

  // spec: AI-032
  // spec: AI-030
  // acceptance: independent
  it("Seitenfrage bietet alle Felder außer `alt` und `image_context`, Bildfrage genau `image`, `alt`, `image_context`, `url`", async () => {
    await edit(q("alpha", "Alpha Check", "user").definition);
    show("Form");
    const offered = () => [...editorDialog().querySelectorAll("[data-ai-input]")].map((e) => e.getAttribute("data-ai-input")).sort();
    const page = ["url", "title", "meta_description", "h1", "h2", "page_text", "word_count", "html_lang", "hreflang_self", "structured_data_types", "page_type", "image"];
    expect(offered()).toEqual([...page].sort());
    await choose("Subject", "Image");
    expect(offered()).toEqual(["alt", "image", "image_context", "url"]);
    const def = json();
    expect(def.subject).toBe("image");
    // Bei einer Bildfrage ist `image` immer Pflichtfeld (K4-62), auch ohne ausdrückliche Angabe.
    expect(JSON.stringify(def.inputs)).toContain('"image"');
    expect(JSON.stringify(def.inputs)).not.toContain('"title"');
    expect(boxes("image")[1]).toBeChecked();
  });

  // spec: AI-032
  // spec: AI-030
  // acceptance: independent
  it("Pflichtfeld und Höchstlänge: Objektform; ohne Pflicht steht wieder der bloße Feldname", async () => {
    await edit({ ...FULL, inputs: ["title"] });
    show("Form");
    fireEvent.click(boxes("title")[1]!);
    expect(json().inputs).toEqual([{ field: "title", required: true }]);
    fireEvent.click(boxes("title")[1]!);
    expect(json().inputs).toEqual(["title"]);
    fireEvent.click(boxes("page_text")[0]!);
    type(/Maximum length/, "8000");
    expect(json().inputs).toEqual(["title", { field: "page_text", max_chars: 8000 }]);
    fireEvent.click(boxes("page_text")[1]!);
    expect(json().inputs).toEqual(["title", { field: "page_text", max_chars: 8000, required: true }]);
    fireEvent.click(boxes("page_text")[0]!);
    expect(json().inputs).toEqual(["title"]);
  });

  // spec: AI-032
  // acceptance: independent
  it.each(["0", "20001", "abc", "1.5"])("ungültige Höchstlänge „%s“ wird geprüft und nicht still weggelassen", async (value) => {
    await edit({ ...FULL, inputs: ["page_text"] });
    show("Form");
    type(/Maximum length/, value);
    const item = (json().inputs as unknown[])[0] as Json;
    expect(item).toMatchObject({ field: "page_text" });
    expect(String(item.max_chars)).toBe(value);
  });

  // spec: AI-030
  // acceptance: independent
  it("Fehler des Kerns stehen im Formular, der Editor bleibt nach „Speichern“ offen", async () => {
    core.handlers.set("ai.questionsSave", () => ({ ok: false, saved: false, errors: [{ field: "/instructions", message: "1 to 2,000 characters" }], warnings: [] }));
    await edit(FULL);
    show("Form");
    type("Instructions", "");
    await waitFor(() => expect(field("Instructions")).toHaveAttribute("aria-invalid", "true"));
    await save();
    expect(editorDialog().textContent).toContain("1 to 2,000 characters");
  });
});

describe("Dropdown „Ausführung“", () => {
  // spec: AI-035
  // acceptance: independent
  it("bietet automatisch, Decisions API und strukturierte Ausgabe je Modell X; Standard ist automatisch", async () => {
    await edit(FULL);
    expect(select("Execution")).toHaveTextContent("Automatic");
    await waitFor(() => expect(calls("ai.settingsGet").length).toBeGreaterThan(0));
    fireEvent.click(select("Execution"));
    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(3));
    const labels = screen.getAllByRole("option").map((o) => o.textContent ?? "");
    expect(labels[0]).toBe("Automatic");
    expect(labels[1]).toBe("Always Decisions API");
    expect(labels[2]).toContain(HAIKU.model);
  });

  // spec: AI-035
  // spec: AI-030
  // acceptance: independent
  it("die Auswahl geht getrennt an den Kern und steht nie in der Fragendatei", async () => {
    await edit(FULL);
    await choose("Execution", new RegExp(HAIKU.model));
    expect(json()).toEqual(FULL);
    const args = await save();
    expect(args.routing).toEqual({ mode: "structured-output", model: HAIKU });
    expect(JSON.parse(args.text)).toEqual(FULL);
  });

  // spec: AI-035
  // acceptance: independent
  it("gespeicherte Ausführung wird gezeigt, bleibt bei anderen Änderungen und lässt sich auf automatisch zurückstellen", async () => {
    await edit(FULL, { mode: "structured-output", model: HAIKU });
    expect(select("Execution")).toHaveTextContent(HAIKU.model);
    show("Form");
    type("Name", "New Name");
    expect(select("Execution")).toHaveTextContent(HAIKU.model);
    await choose("Execution", "Automatic");
    expect((await save()).routing?.mode).toBe("automatic");
  });

  // spec: AI-035
  // acceptance: independent
  it("Bezeichnungen auf Deutsch", async () => {
    await edit(FULL);
    await language("de");
    expect(tab("Formular")).toBeInTheDocument();
    expect(select("Ausführung")).toHaveTextContent("Automatisch");
    fireEvent.click(select("Ausführung"));
    expect(await screen.findByRole("option", { name: "Immer Decisions API" })).toBeInTheDocument();
  });
});
