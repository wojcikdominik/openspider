// M4-D06b: Formular des Fragen-Editors und Dropdown „Ausführung“ (08 AI-030, AI-031, AI-032, AI-035) gegen einen Mock-Kern.
// Fixtures: `tests/fixtures/ai/questions-ui/*.question.json`.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { setAiPreview } from "../preview";
import { definitionText, type QuestionFieldError, type QuestionRouting, type QuestionsView } from "./api";
import { editInput, jsonOnlyKeys, readDefinition, selectInput, toText, withKey, withScope, withSubject, withType, type Json, type Stash } from "./definition";
import { NEW_QUESTION, openQuestionLibrary, QuestionLibraryDialog, useQuestionLibrary } from "./LibraryDialog";
import { QuestionEditor } from "./QuestionEditor";

const file = (name: string): string => readFileSync(resolve(process.cwd(), "../../tests/fixtures/ai/questions-ui", `${name}.question.json`), "utf8");
const canonical = (name: string): string => definitionText(JSON.parse(file(name)));
const parsed = (name: string): Json => JSON.parse(file(name)) as Json;

let core: MockCore;
let errors: QuestionFieldError[];
const option = (provider: string, model: string, endpoint: string, assignable = true) => ({ provider, model, endpoint, assignable });

beforeEach(async () => {
  core = new MockCore();
  errors = [];
  setClient(createClient(core.transport("questions-d06b")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  core.handlers.set("ai.questionsSave", (a) => ({ ok: errors.length === 0, saved: !(a as { dryRun?: boolean }).dryRun, id: "x", version: "1.0.0", errors, warnings: [] }));
  core.handlers.set("ai.settingsGet", () => ({
    tasks: [
      { task: "decision", models: [option("openai", "gpt-6-luna", "decisions"), option("anthropic", "claude-haiku-5-5", "messages"), option("openai", "locked", "responses", false)] },
      { task: "decision-vision", models: [option("openai", "gpt-6-vision", "responses")] },
    ],
  }));
});
afterEach(async () => {
  cleanup();
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

type SaveArgs = { text: string; dryRun?: boolean; routing?: QuestionRouting };
const saves = () => core.calls.filter((c) => c.cmd === "ai.questionsSave").map((c) => c.args as SaveArgs);

async function open(text: string, routing?: QuestionRouting) {
  const onSaved = vi.fn();
  render(<QuestionEditor target={{ previousId: "x", name: "X", text, routing }} segments={["Blog", "Shop"]} track={(p) => p} onClose={() => undefined} onSaved={onSaved} />);
  const dialog = await screen.findByRole("dialog");
  return { dialog, onSaved };
}
const tab = (name: "Form" | "JSON") => fireEvent.click(screen.getByRole("tab", { name }));
/** Text der JSON-Ansicht. */
function json(): string {
  tab("JSON");
  const text = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Question file (JSON)" }).value;
  tab("Form");
  return text;
}
const setJson = (text: string) => {
  tab("JSON");
  fireEvent.change(screen.getByRole("textbox", { name: "Question file (JSON)" }), { target: { value: text } });
};
const type = (name: string, value: string) => fireEvent.change(screen.getByRole("textbox", { name }), { target: { value } });
const row = (field: string) => document.querySelector<HTMLElement>(`tr[data-ai-input="${field}"]`)!;
const boxes = (field: string) => within(row(field)).getAllByRole<HTMLInputElement>("checkbox");
async function choose(label: string, name: string) {
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`${label}$`) }));
  fireEvent.click(await screen.findByRole("option", { name }));
}

describe("Definition lesen und schreiben", () => {
  // spec: AI-030 [M4]
  it("jede Fixture kommt unverändert zurück; eine Änderung betrifft nur ihren Schlüssel", () => {
    for (const name of ["product-page", "blog-tone", "image-alt"]) {
      const def = readDefinition(file(name))!;
      expect(toText(def), name).toBe(canonical(name));
      const renamed = withKey(def, "name", "New name");
      expect(Object.keys(renamed), name).toEqual(Object.keys(def));
      expect({ ...renamed, name: def.name }, name).toEqual(def);
    }
  });

  // spec: AI-030 [M4]
  it("Schlüssel ohne Formularfeld bleiben stehen und werden genannt; unerwartete Formen lehnt das Formular ab", () => {
    const def = { ...parsed("product-page"), thresholds: { min_confidence: 0.7 }, issues: [{ id: "a" }], segment: "S", params: { n: 1 } };
    const next = withType(withScope(withKey(def, "instructions", "Other"), "segment", "Blog"), "score", { inputs: {} });
    for (const key of ["thresholds", "issues", "segment", "params"] as const) expect(next[key]).toEqual(def[key]);
    expect(jsonOnlyKeys(def)).toEqual(["thresholds", "issues", "segment", "params"]);
    for (const bad of ["{", "[]", "null", '{"inputs":"url"}', '{"inputs":[{"max_chars":3}]}', '{"scope":[]}', '{"name":3}', '{"choices":["a"]}']) expect(readDefinition(bad), bad).toBeNull();
  });

  // spec: AI-030 [M4]
  // spec: AI-032 [M4]
  it("Feld nie doppelt, an seiner Stelle; ohne Pflichtfeld und Höchstlänge steht nur der Name", () => {
    expect(selectInput(["url", "h1"], "title", true)).toEqual(["url", "title", "h1"]);
    expect(selectInput(["url", { field: "title", required: true }], "title", true)).toEqual(["url", { field: "title", required: true }]);
    expect(selectInput(["url", "h1", "url"], "url", false)).toEqual(["h1"]);
    const both = editInput(editInput(["page_text"], "page_text", { max_chars: 3000 }), "page_text", { required: true });
    expect(both).toEqual([{ field: "page_text", max_chars: 3000, required: true }]);
    expect(editInput(both, "page_text", { required: false })).toEqual([{ field: "page_text", max_chars: 3000 }]);
    expect(editInput([{ field: "page_text", max_chars: 3000 }], "page_text", { max_chars: undefined })).toEqual(["page_text"]);
  });

  // spec: AI-030 [M4]
  it("Typ und Gegenstand hin und zurück verlieren nichts", () => {
    const stash: Stash = { inputs: {} };
    const blog = parsed("blog-tone");
    const predicate = withType(blog, "predicate", stash);
    expect(predicate).not.toHaveProperty("choices");
    expect(withType(predicate, "choice", stash)).toEqual(blog);
    const image = withSubject(blog, "image", stash);
    expect(image.inputs).toEqual(["image"]);
    expect(withSubject(image, "page", stash)).toEqual(blog);
  });
});

describe("Formular", () => {
  // spec: AI-030 [M4]
  it("öffnet mit dem Formular; was es nicht darstellen kann, öffnet in der JSON-Ansicht mit dem Fehler", async () => {
    const selected = () => screen.getAllByRole("tab").find((x) => x.getAttribute("aria-selected") === "true")!.textContent;
    for (const text of [NEW_QUESTION, canonical("product-page"), canonical("blog-tone"), canonical("image-alt")]) {
      await open(text);
      expect(selected()).toBe("Form");
      expect(document.querySelector("[data-ai-question-form]")).not.toBeNull();
      cleanup();
    }
    errors = [{ field: "/inputs", message: "expected a list" } as QuestionFieldError];
    for (const text of ['{ "id": ', '{ "id": "x", "inputs": "url" }']) {
      await open(text);
      expect(selected()).toBe("JSON");
      expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Question file (JSON)" }).value).toBe(text);
      await waitFor(() => expect(document.querySelector('[data-ai-question-check] [data-field="/inputs"]')).not.toBeNull());
      cleanup();
    }
  });

  // spec: AI-030 [M4]
  // spec: AI-032 [M4]
  it("Feldauswahl, Pflichtfeld und Höchstlänge landen in der JSON-Ansicht; bloßes Ansehen ändert nichts", async () => {
    const text = file("product-page");
    await open(text);
    tab("Form");
    expect(json()).toBe(text);
    expect(boxes("title").map((b) => b.checked)).toEqual([true, true]);
    expect(boxes("h1").map((b) => b.checked)).toEqual([true, false]);
    expect(boxes("page_text")[1]!.disabled).toBe(true);
    expect(document.querySelectorAll('tr[data-ai-input="title"]')).toHaveLength(1);
    expect(row("alt")).toBeNull();

    fireEvent.click(boxes("title")[1]!);
    fireEvent.click(boxes("page_text")[0]!);
    type("Maximum length of page_text (characters)", "3000");
    fireEvent.click(boxes("page_text")[1]!);
    expect(JSON.parse(json())).toEqual({ ...parsed("product-page"), inputs: ["url", "title", "h1", { field: "page_text", max_chars: 3000, required: true }] });
    type("Maximum length of page_text (characters)", "");
    fireEvent.click(boxes("page_text")[1]!);
    fireEvent.click(boxes("title")[1]!);
    fireEvent.click(boxes("page_text")[0]!);
    expect(json()).toBe(canonical("product-page"));
  });

  // spec: AI-030 [M4]
  it("Änderungen der JSON-Ansicht erscheinen im Formular; unlesbarer Text zeigt einen Hinweis und bleibt stehen", async () => {
    await open(file("product-page"));
    setJson(definitionText({ ...parsed("product-page"), name: "From JSON", inputs: ["url", "url"] }));
    tab("Form");
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Name" }).value).toBe("From JSON");
    expect(document.querySelectorAll('tr[data-ai-input="url"]')).toHaveLength(1);
    setJson('{ "name": ');
    tab("Form");
    expect(document.querySelector("[data-ai-question-form]")).toBeNull();
    expect(document.querySelector("[data-ai-question-form-unavailable]")).not.toBeNull();
    expect(json()).toBe('{ "name": ');
  });

  // spec: AI-030 [M4]
  it("Werte hinzufügen, ordnen und entfernen", async () => {
    await open(file("blog-tone"));
    tab("Form");
    const values = () => (JSON.parse(json()) as { choices: { value: string }[] }).choices.map((c) => c.value);
    fireEvent.click(screen.getByRole("button", { name: "Move entry 2 up" }));
    expect(values()).toEqual(["casual", "formal", "other"]);
    fireEvent.click(screen.getByRole("button", { name: "Add value" }));
    type("Value 4", "ironic");
    expect(values()).toEqual(["casual", "formal", "other", "ironic"]);
    fireEvent.click(screen.getByRole("button", { name: "Remove entry 1" }));
    expect(values()).toEqual(["formal", "other", "ironic"]);
  });

  // spec: AI-030 [M4]
  it("Geltungsbereich: Statuscodes als Zahlen, Segment aus dem Profil; leer entfällt scope", async () => {
    await open(file("product-page"));
    tab("Form");
    type("Status codes", "200, 404, ");
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Status codes" }).value).toBe("200, 404, ");
    await choose("Segment", "Shop");
    expect((JSON.parse(json()) as Json).scope).toEqual({ status_codes: [200, 404], segment: "Shop" });
    type("Status codes", "");
    await choose("Segment", "No segment");
    expect(json()).toBe(canonical("product-page"));
  });

  // spec: AI-030 [M4]
  it("Fehler der Live-Prüfung stehen am Feld", async () => {
    errors = [{ field: "/id", message: "must be a slug" } as QuestionFieldError];
    await open(file("product-page"));
    tab("Form");
    await waitFor(() => expect(screen.getByRole("textbox", { name: "ID" })).toHaveAttribute("aria-invalid", "true"));
    expect(screen.getByRole("textbox", { name: "Name" })).not.toHaveAttribute("aria-invalid", "true");
  });
});

describe("Ausführung", () => {
  // spec: AI-035 [M4]
  // spec: AI-031 [M4]
  it("bietet nur zuweisbare Modelle ohne Decisions-Endpunkt; die Wahl geht als routing mit, nicht in die Fragendatei", async () => {
    const { dialog, onSaved } = await open(file("product-page"));
    await waitFor(() => expect(saves().length).toBeGreaterThan(0));
    expect(saves()[0]).not.toHaveProperty("routing");
    await waitFor(() => expect(screen.queryByText(/No model for structured output/)).toBeNull());
    await act(async () => undefined);
    fireEvent.click(screen.getByRole("button", { name: /Execution$/ }));
    expect((await screen.findAllByRole("option")).map((o) => o.textContent)).toEqual([
      "Automatic", "Always Decisions API", "Always structured output with anthropic · claude-haiku-5-5 (messages)",
    ]);
    fireEvent.click(screen.getByRole("option", { name: /claude-haiku-5-5/ }));
    const save = within(dialog).getByRole("button", { name: "Save" });
    await waitFor(() => expect(save).toBeEnabled());
    fireEvent.click(save);
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    // Die verzögerte Live-Prüfung kann nach dem Speichern noch laufen; gemeint ist der Aufruf, der speichert.
    const last = saves().find((s) => !s.dryRun)!;
    expect(last.routing).toEqual({ mode: "structured-output", model: { provider: "anthropic", model: "claude-haiku-5-5", endpoint: "messages" } });
    expect(last.text).toBe(file("product-page"));
  });

  // spec: AI-035 [M4]
  it("zeigt ein gespeichertes Modell, das nicht mehr in der Liste steht, und sendet es ungeändert nicht mit", async () => {
    core.handlers.set("ai.settingsGet", () => {
      throw new Error("not available");
    });
    await open(file("product-page"), { mode: "structured-output", model: { provider: "openai", model: "old-model", endpoint: "responses" } });
    expect(await screen.findByRole("button", { name: /old-model \(responses\) Execution$/ })).toBeInTheDocument();
    await waitFor(() => expect(saves().length).toBeGreaterThan(0));
    expect(saves().every((s) => s.routing === undefined)).toBe(true);
  });

  // spec: AI-035 [M4]
  // spec: AI-031 [M4]
  it("lässt sich bei einer Systemfrage in der Bibliothek stellen, ohne Kopie; Fehler des Kerns erscheinen im Dialog", async () => {
    const definition = { ...parsed("product-page"), id: "soft-404", name: "Soft 404" };
    const view: QuestionsView = {
      system: [{ id: "soft-404", name: "Soft 404", version: "1.0.0", type: "predicate", subject: "page", origin: "system", active: false, state: "ok", segment: null, template: false, notices: [], errors: [], definition }],
      user: [],
      active: [],
      segments: [],
      storedVersions: {},
      routing: {},
    };
    let reject = false;
    core.handlers.set("ai.questionsList", () => structuredClone(view));
    core.handlers.set("ai.questionsRouting", (a) => {
      const { id, routing } = a as { id: string; routing: QuestionRouting };
      if (reject) return { ok: false, errors: [{ field: "/routing/model", message: "no model", code: "routing-model" }], routing: view.routing };
      view.routing = routing.mode === "automatic" ? {} : { [id]: routing };
      return { ok: true, errors: [], routing: view.routing };
    });
    const onChanged = vi.fn();
    await act(async () => {
      await setAiPreview(true);
    });
    render(<QuestionLibraryDialog />);
    act(() => openQuestionLibrary(onChanged));
    const select = () => screen.findByRole("button", { name: /Execution: Soft 404$/ });
    const pick = async (name: RegExp) => {
      fireEvent.click(await select());
      fireEvent.click(await screen.findByRole("option", { name }));
    };
    expect(await select()).toHaveTextContent("Automatic");
    await act(async () => undefined);
    await pick(/claude-haiku-5-5/);
    await waitFor(async () => expect(await select()).toHaveTextContent("claude-haiku-5-5"));
    await pick(/^Automatic$/);
    await waitFor(async () => expect(await select()).toHaveTextContent("Automatic"));
    const calls = () => core.calls.filter((c) => c.cmd.startsWith("ai.questions") && c.cmd !== "ai.questionsList");
    expect(calls().map((c) => [c.cmd, c.args])).toEqual([
      ["ai.questionsRouting", { id: "soft-404", routing: { mode: "structured-output", model: { provider: "anthropic", model: "claude-haiku-5-5", endpoint: "messages" } } }],
      ["ai.questionsRouting", { id: "soft-404", routing: { mode: "automatic" } }],
    ]);
    expect(onChanged).toHaveBeenCalledTimes(2);

    reject = true;
    await pick(/^Always Decisions API$/);
    await waitFor(() => expect(document.querySelector('[data-ai-question-library] [data-field="/routing/model"]')).not.toBeNull());
    expect(await select()).toHaveTextContent("Automatic");
    act(() => useQuestionLibrary.setState({ open: false, onChanged: null }));
  });
});
