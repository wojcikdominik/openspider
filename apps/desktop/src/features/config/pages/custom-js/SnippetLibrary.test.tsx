import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { setLanguage } from "../../../../i18n";
import { SnippetLibrary, TEMPLATES } from "./SnippetLibrary";

beforeEach(async () => { await setLanguage("en"); });
afterEach(cleanup);

// spec: INTEG-069
it("bietet die sieben KI-Vorlagen an und fügt eine mit freiem Namen und Platzhalter hinzu", async () => {
  expect(TEMPLATES.map((t) => t.id)).toEqual([
    "llm-alt-text-gemini", "llm-alt-text-openai", "llm-sentiment-intent-language-gemini", "llm-sentiment-intent-language-openai",
    "page-embedding-gemini", "page-embedding-openai", "passage-embeddings",
  ]);
  const onAdd = vi.fn();
  render(<SnippetLibrary taken={["passage VECTORS"]} disabled={false} onAdd={onAdd} />);
  fireEvent.click(screen.getByRole("button", { name: "Add from library…" }));
  const dialog = await screen.findByRole("dialog");
  // Jede Vorlage hat Namen und Beschreibung statt eines Schlüssels.
  expect(dialog.textContent).not.toMatch(/snippet-lib-/);
  fireEvent.click(within(dialog).getByRole("button", { name: "Add Passage vectors" }));
  expect(onAdd).toHaveBeenCalledTimes(1);
  expect(onAdd.mock.calls[0]![0]).toMatchObject({ name: "Passage vectors 2", kind: "extraction", content_types: ["text/html"] });
  expect(onAdd.mock.calls[0]![0].code).toContain("const API_KEY = 'YOUR_API_KEY'");
});
