// Prompt-Bibliothek (04 INTEG-168, INTEG-169): Antworten von `ai.promptsLibrary` (`crates/os-app/src/commands/ai_prompt_library.rs`).
import { ai } from "../../../../ipc/ai";
import type { JsonValue } from "../../../../ipc/gen/serde_json/JsonValue";
import type { PromptDraft } from "../model";

export type LibrarySource = "system" | "user";

export type LibraryView = Record<LibrarySource, PromptDraft[]>;

export interface Taken {
  prompt: PromptDraft;
  /** Ob der verbundene Anbieter das Modell nennt; `null` = nicht geprüft. */
  available: boolean | null;
  /** Passende Modelle des Anbieters zur Auswahl. */
  models: string[];
}

/** Angaben eines Anbieters in einer Bibliotheksdatei. */
export interface ProviderPart {
  providerSystemPrompt?: string;
  providerSendEmptyInput?: boolean;
}
export type ProviderParts = Record<string, ProviderPart>;

export interface Imported {
  added: number;
  known: number;
  providers: ProviderParts;
}

const invoke = async <T,>(args: Record<string, unknown>): Promise<T> => (await ai.promptsLibrary(args as JsonValue)) as unknown as T;

export const libraryApi = {
  list: () => invoke<LibraryView>({ op: "list" }),
  /** Ein Prompt der Bibliothek mit einer Kennung, die nicht in `taken` steht. */
  take: (source: LibrarySource, prompt: PromptDraft, taken: string[]) => invoke<Taken>({ op: "take", source, provider: prompt.provider, id: prompt.id, taken }),
  save: (prompt: PromptDraft) => invoke<{ id: string; added: boolean }>({ op: "save", prompt }),
  remove: (prompt: PromptDraft) => invoke<{ removed: boolean }>({ op: "remove", provider: prompt.provider, id: prompt.id }),
  import: (from: { text: string } | { path: string }) => invoke<Imported>({ op: "import", ...from }),
  /** Ohne `path` kommt der Text der Datei in der Antwort zurück. */
  export: (path: string | null, providers: ProviderParts) => invoke<{ text: string; path: string | null; prompts: number }>({ op: "export", path, providers }),
};
