// Prompt-Bibliothek (04 INTEG-168, INTEG-169) gegen MockCore in der Form von `ai.promptsLibrary`
// (`crates/os-app/src/commands/ai_prompt_library.rs`).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { IpcError, localError } from "../../../../ipc/errors";
import { MockCore } from "../../../../ipc/transport/mock";
import type { PromptDraft } from "../model";
import { PromptLibraryDialog, SaveToLibrary } from "./LibraryDialog";

type Json = Record<string, unknown>;
const ALT: PromptDraft = { id: "alt-text", name: "Alt text", provider: "openai", category: "chat", model: "gpt-6-luna", input: { type: "image" }, prompt: "Describe." };
const OWN: PromptDraft = { ...ALT, id: "eigen", name: "Eigener" };

let core: MockCore;
let answers: Record<string, unknown>;
const sent = (op: string) => core.calls.filter((c) => c.cmd === "ai.promptsLibrary" && (c.args as Json).op === op).map((c) => c.args as Json);

beforeEach(async () => {
  core = new MockCore();
  answers = { list: { system: [ALT], user: [OWN] }, take: { prompt: { ...ALT, id: "alt-text-2" }, available: true, models: ["gpt-6-luna"] } };
  core.handlers.set("ai.promptsLibrary", (args) => {
    const answer = answers[(args as Json).op as string];
    if (answer instanceof Error) throw answer;
    return answer;
  });
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); });

async function open(props: Partial<Parameters<typeof PromptLibraryDialog>[0]> = {}) {
  const onAdd = vi.fn();
  const onProviders = vi.fn();
  render(<PromptLibraryDialog isOpen taken={["alt-text"]} room providerNames={{ openai: "OpenAI" }} providers={{}} onAdd={onAdd} onProviders={onProviders} onClose={() => undefined} {...props} />);
  await screen.findByRole("button", { name: "Add Alt text (OpenAI)" });
  return { onAdd, onProviders };
}
const userTab = () => fireEvent.click(screen.getByRole("tab", { name: "User" }));

describe("Aus Bibliothek hinzufügen", () => {
  // spec: INTEG-168
  it("übernimmt eine Vorlage mit freier Kennung in den Entwurf", async () => {
    const { onAdd } = await open();
    fireEvent.click(screen.getByRole("button", { name: "Add Alt text (OpenAI)" }));
    await waitFor(() => expect(onAdd).toHaveBeenCalledWith({ ...ALT, id: "alt-text-2" }));
    expect(sent("take")).toEqual([{ op: "take", source: "system", provider: "openai", id: "alt-text", taken: ["alt-text"] }]);
    expect(screen.getByText("“Alt text” is now in the list of prompts.")).toBeVisible();
  });

  // spec: INTEG-168
  it("bietet ein anderes Modell an, wenn der verbundene Anbieter das der Vorlage nicht nennt", async () => {
    answers.take = { prompt: ALT, available: false, models: ["gpt-6-sol", "gpt-6-terra"] };
    const { onAdd } = await open();
    fireEvent.click(screen.getByRole("button", { name: "Add Alt text (OpenAI)" }));
    const choice = await screen.findByRole("group", { name: "Template model not available" });
    expect(onAdd).not.toHaveBeenCalled();
    fireEvent.click(within(choice).getByRole("button", { name: /Available model/ }));
    fireEvent.click(await screen.findByRole("option", { name: "gpt-6-terra" }));
    fireEvent.click(await screen.findByRole("button", { name: "Add with this model" }));
    expect(onAdd).toHaveBeenCalledWith({ ...ALT, model: "gpt-6-terra" });
  });

  // spec: INTEG-168
  it("übernimmt ohne Verbindung ohne Prüfung und fügt nichts über der Höchstzahl hinzu", async () => {
    answers.take = { prompt: ALT, available: null, models: [] };
    const { onAdd } = await open();
    fireEvent.click(screen.getByRole("button", { name: "Add Alt text (OpenAI)" }));
    await waitFor(() => expect(onAdd).toHaveBeenCalledWith(ALT));
    cleanup();
    await open({ room: false });
    expect(screen.getByRole("button", { name: "Add Alt text (OpenAI)" })).toBeDisabled();
  });
});

describe("Benutzerbibliothek", () => {
  // spec: INTEG-169
  it("speichert, löscht, exportiert und importiert eigene Prompts", async () => {
    answers = { ...answers, remove: { removed: true }, export: { text: "{\"prompts\":[]}", path: null, prompts: 1 }, import: { added: 2, known: 1, providers: {} } };
    await open({ providers: { openai: { providerSendEmptyInput: true } } });
    userTab();
    fireEvent.click(screen.getByRole("button", { name: "Delete Eigener (OpenAI) from the library" }));
    await waitFor(() => expect(sent("remove")).toEqual([{ op: "remove", provider: "openai", id: "eigen" }]));
    fireEvent.click(screen.getByText("Import and export"));
    fireEvent.click(screen.getByRole("button", { name: "Export…" }));
    expect(await screen.findByRole("textbox", { name: "Content of the export file" })).toHaveValue("{\"prompts\":[]}");
    expect(sent("export")).toEqual([{ op: "export", path: null, providers: { openai: { providerSendEmptyInput: true } } }]);
    fireEvent.change(screen.getByRole("textbox", { name: /Or paste/ }), { target: { value: "{}" } });
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    expect(await screen.findByText("2 prompts imported, 1 already existed.")).toBeVisible();
    expect(sent("import")).toEqual([{ op: "import", text: "{}" }]);
  });

  // spec: INTEG-169
  // spec: INTEG-190
  it("übernimmt Anbietereinstellungen einer Datei nur auf Knopfdruck", async () => {
    const parts = { openai: { providerSendEmptyInput: true } };
    answers.import = { added: 0, known: 1, providers: { ...parts, gemini: { providerSystemPrompt: "x" } } };
    const { onProviders } = await open();
    userTab();
    fireEvent.click(screen.getByText("Import and export"));
    fireEvent.change(screen.getByRole("textbox", { name: /Or paste/ }), { target: { value: "{}" } });
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    expect(await screen.findByText("The file also contains settings for OpenAI.")).toBeVisible();
    expect(onProviders).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Apply settings" }));
    expect(onProviders).toHaveBeenCalledWith(parts);
  });

  // spec: INTEG-169
  it("legt einen Prompt des Entwurfs in der Bibliothek ab und nennt den Grund einer Ablehnung", async () => {
    answers.save = { id: "eigen", added: true };
    render(<SaveToLibrary prompt={OWN} />);
    fireEvent.click(screen.getByRole("button", { name: "Save to library" }));
    expect(await screen.findByText("Saved to the library.")).toBeVisible();
    expect(sent("save")).toEqual([{ op: "save", prompt: OWN }]);
    answers.save = new IpcError({ ...localError("InvalidInput", "err-ai-prompts-library"), args: { de: "Grund", en: "Reason" } });
    fireEvent.click(screen.getByRole("button", { name: "Save to library" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Reason");
  });
});
