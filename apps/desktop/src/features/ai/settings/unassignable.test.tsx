// A4-06 (Nutzer-Abnahme 1.1): Mit verbundenen Konten kennt die Modellwahl je Aufgabe oft Hunderte nicht zuweisbare Modelle. Der
// Hinweis „Nicht zuweisbar: …“ steht eingeklappt unter einer Zusammenfassung mit Anzahl und verliert keinen Namen. Fixture-Zeilen
// mit erfundenen Modellnamen (`fx-blocked-<n>`).
import { afterEach, describe, expect, it } from "vitest";
import { act, cleanup, render } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import type { ModelOption, TaskRow } from "./api";
import { TaskTableView } from "./TaskTable";

const LUNA = { provider: "openai", model: "gpt-6-luna", endpoint: "responses" } as const;

function blocked(n: number): ModelOption[] {
  return Array.from({ length: n }, (_, i) => ({
    provider: "openrouter", model: `fx-blocked-${i + 1}`, endpoint: "chat-completions", source: "live", capabilitiesKnown: true,
    assignable: false, missing: ["structured_output"], reasoningLevels: [], maxOutputTokens: null,
  }) as ModelOption);
}

function row(models: ModelOption[]): TaskRow {
  return {
    task: "suggest-title",
    model: null,
    fallback: [],
    defaultModel: LUNA,
    defaultFallback: [],
    isDefault: true,
    effectiveModel: LUNA,
    effectiveFallback: [],
    models: [{ ...LUNA, source: "catalog", capabilitiesKnown: true, assignable: true, missing: [], reasoningLevels: ["off", "low"], maxOutputTokens: 128000 }, ...models],
    reasoning: null,
    maxTokens: null,
    temperature: null,
    maxInputChars: null,
    status: null,
    plannedModel: null,
    assignmentError: null,
  } as TaskRow;
}

afterEach(async () => {
  cleanup();
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Nicht zuweisbare Modelle in der Modellwahl je Aufgabe (A4-06)", () => {
  // spec: AI-011 [M4]
  // spec: AI-010 [M4]
  it("300 nicht zuweisbare Modelle: eingeklappt mit Anzahl, aufgeklappt ein rollbarer Bereich mit allen Namen", () => {
    const { container } = render(<TaskTableView rows={[row(blocked(300))]} onSetTask={() => undefined} onReset={() => undefined} />);
    const details = container.querySelector<HTMLDetailsElement>("details[data-ai-unassignable-count]")!;
    expect(details).not.toBeNull();
    expect(details.open).toBe(false);
    expect(details.getAttribute("data-ai-unassignable-count")).toBe("300");
    expect(details.querySelector("summary")!.textContent).toBe("300 models not assignable");
    const region = details.querySelector<HTMLElement>("[role='region']")!;
    expect(region.getAttribute("aria-label")).toBe("300 models not assignable");
    expect(region.tabIndex).toBe(0);
    expect(region.classList.contains("os-ai-unassignable-list")).toBe(true);
    const text = details.querySelector("[data-ai-unassignable]")!.textContent!;
    expect(text.startsWith("Not assignable: fx-blocked-1 (structured_output); ")).toBe(true);
    for (const n of [1, 150, 300]) expect(text).toContain(`fx-blocked-${n} (structured_output)`);
    expect(text.split("; ")).toHaveLength(300);
  });

  // spec: AI-011 [M4]
  it("Einzahl und Deutsch: „1 Modell nicht zuweisbar“; ohne nicht zuweisbare Modelle kein Hinweis", async () => {
    await act(async () => {
      await setLanguage("de");
    });
    const { container, rerender } = render(<TaskTableView rows={[row(blocked(1))]} onSetTask={() => undefined} onReset={() => undefined} />);
    expect(container.querySelector("details[data-ai-unassignable-count] summary")!.textContent).toBe("1 Modell nicht zuweisbar");
    expect(container.querySelector("[data-ai-unassignable]")!.textContent).toBe("Nicht zuweisbar: fx-blocked-1 (structured_output)");
    rerender(<TaskTableView rows={[row(blocked(2))]} onSetTask={() => undefined} onReset={() => undefined} />);
    expect(container.querySelector("details[data-ai-unassignable-count] summary")!.textContent).toBe("2 Modelle nicht zuweisbar");
    rerender(<TaskTableView rows={[row([])]} onSetTask={() => undefined} onReset={() => undefined} />);
    expect(container.querySelector("details[data-ai-unassignable-count]")).toBeNull();
  });
});

describe("Modelle in Ollamas Cloud", () => {
  // spec: AI-011 [M4]
  // spec: AI-006 [M4]
  it("tragen in Auswahl und Hinweis den Text „Cloud“", () => {
    const option = (model: string, cloud: boolean, missing: string[]) =>
      ({ provider: "ollama", model, endpoint: "chat-completions", source: "live", capabilitiesKnown: true, assignable: missing.length === 0, missing, reasoningLevels: [], maxOutputTokens: null, cloud }) as ModelOption;
    const chosen = { provider: "ollama", model: "alias", endpoint: "chat-completions" } as const;
    const r = { ...row([option("alias", true, []), option("lokal", false, []), option("gemma4:cloud", true, ["policy"])]), model: chosen, effectiveModel: chosen, plannedModel: chosen } as TaskRow;
    const { container } = render(<TaskTableView rows={[r]} onSetTask={() => undefined} onReset={() => undefined} />);
    expect(container.textContent).toContain("ollama · alias (chat-completions) · Cloud");
    expect(container.querySelector("[data-ai-unassignable]")!.textContent).toBe("Not assignable: gemma4:cloud · Cloud (policy)");
    expect(container.textContent).not.toContain("lokal (chat-completions) · Cloud");
  });
});
