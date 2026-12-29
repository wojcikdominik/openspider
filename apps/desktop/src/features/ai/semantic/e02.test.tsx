// Eigener Prompt als Embedding-Quelle und Exporte der Vektoren und der Trefferliste (04 INTEG-180, INTEG-185, INTEG-188; 06 OUT-025,
// OUT-069).
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { setLanguage, getT } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { ExportDialog } from "../../export/ExportDialog";
import type { ExportRequest } from "../../export/model";
import { semanticMessage, setLabel } from "./api";
import { EmbeddingsSettings } from "./EmbeddingsSettings";

let core: MockCore;
beforeEach(async () => {
  core = new MockCore();
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
  await usePrefs.getState().load();
  core.handlers.set("export.suggestName", () => "name");
});
afterEach(() => { cleanup(); setClient(null); });

// spec: INTEG-180, INTEG-166
it("Quelle: der mitgelieferte Prompt zuerst, danach nur eigene Prompts der Kategorie Embeddings; Unbekanntes bleibt sichtbar", () => {
  const values: Record<string, unknown> = { "embeddings.enabled": true, "embeddings.source_prompt": "weg", "ai.prompts": [{ id: "chat", category: "chat" }, { id: "thema", name: "Thema", category: "embeddings" }, { id: "ohne-namen", category: "embeddings" }, null] };
  const set = vi.fn();
  const value = { draft: { get: (path: string) => values[path], set, issues: [], saved: {}, defaultRows: [], cfg: {}, validatedConfig: {} }, runMode: null } as unknown as ConfigContextValue;
  render(<ConfigProvider value={value}><EmbeddingsSettings /></ConfigProvider>);
  const select = screen.getByRole("combobox", { name: "Embedding source" }) as HTMLSelectElement;
  expect([...select.options].map((o) => o.text)).toEqual(["Default (page text)", "Thema", "ohne-namen", "Not found: weg"]);
  expect(screen.getByText("Input, provider, model and dimensions come from this prompt.")).toBeInTheDocument();
  fireEvent.change(select, { target: { value: "thema" } });
  expect(set).toHaveBeenLastCalledWith("embeddings.source_prompt", "thema");
});

// spec: INTEG-188
it("Sätze eigener Prompts tragen deren Namen; der Grund eines unbrauchbaren Prompts steht in der Sprache der Oberfläche", async () => {
  const set = { promptName: "Thema", provider: "ollama", model: "nomic", dimensions: 256, vectors: 3 };
  expect(setLabel(set, getT())).toBe("Thema: ollama · nomic · 256 dimensions · 3 pages");
  const error = { code: "InvalidInput", messageKey: "err-embeddings-prompt-unusable", args: { prompt: "Thema", de: "Kein Modell gewählt", en: "No model selected" }, retryable: false } as never;
  expect(semanticMessage(error, getT())).toBe("The prompt “Thema” cannot run: No model selected");
  await setLanguage("de");
  expect(semanticMessage(error, getT())).toBe("Der Prompt „Thema“ kann nicht laufen: Kein Modell gewählt");
});

function dialog(request: ExportRequest) {
  render(<ExportDialog request={request} onClose={() => undefined} onStarted={() => undefined} />);
  return within(screen.getByRole("dialog"));
}

// spec: OUT-069
it("Vektoren mit zu vielen Dimensionen für eine Excel-Zelle: nur CSV, mit Hinweis", async () => {
  let dimensions = 3072;
  core.handlers.set("ai.semanticStatus", () => ({ sets: [{ dimensions, selected: true }] }));
  dialog({ kind: "bulk", name: "AI:Embeddings" });
  expect(await screen.findByRole("note")).toHaveTextContent("Only CSV is available here.");
  cleanup();
  dimensions = 1536;
  dialog({ kind: "bulk", name: "AI:Embeddings" });
  await waitFor(() => expect(core.calls.filter((c) => c.cmd === "ai.semanticStatus")).toHaveLength(2));
  expect(screen.queryByRole("note")).toBeNull();
});

// spec: OUT-025
it("Export als Excel öffnet den Dialog mit diesem Format", async () => {
  dialog({ kind: "sidebar", which: "semanticSearch", format: "xlsx" });
  await waitFor(() => expect(core.calls.filter((c) => c.cmd === "export.suggestName").at(-1)?.args).toMatchObject({ target: { format: "xlsx", name: "semanticSearch" } }));
});
