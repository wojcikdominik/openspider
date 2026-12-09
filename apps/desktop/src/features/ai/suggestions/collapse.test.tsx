// Fix 1.1.1, Befund A4-19: eingeklappter Prüfbereich der KI-Vorschläge (08 AI-076, Nachtrag 09.12.2026). Eingeklappt nur die
// Schaltfläche „Ausklappen“ (Symbol mit zugänglichem Namen, `aria-expanded = false`); Überschrift, „Vorschläge erzeugen …“,
// Hinweise und Inhalt sind weder sichtbar noch per Tastatur erreichbar. Der Zustand steht in der UI-Zustandsdatei
// (`ui-state.json`, Abschnitt `aiSuggestionsReview`) und gilt nach einem Neustart weiter. Fixture: MockCore mit
// `ai.suggestDetail` in der Form des Kerns und dem UI-Zustand des Mock-Kerns.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { setLanguage } from "../../../i18n";
import { usePrefs } from "../../../state/prefs";
import { normalizeUiState, useLayout } from "../../../state/layout";
import { useTabs } from "../../../state/tabs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { useDetailSelection } from "../../detail/frame/selection";
import { setAiPreview } from "../preview";
import { SuggestionsReviewHost } from "./host";
import { REVIEW_LAYOUT_KEY, reviewOpen } from "./layout";
import type { SuggestDetail } from "./model";

const DETAIL: SuggestDetail = {
  urlId: 2,
  address: "http://ai.test:8080/b/",
  elements: [
    {
      element: "title", label: "Title", current: "Rucksäcke Shop", currentPixelWidth: 130, status: "Valid", provisional: false,
      violations: [], review: "Open", accepted: null, model: "gpt-6-luna", generatedAt: "2026-11-26T09:00:00Z", focus: null, rounds: 1,
      candidates: [{ index: 1, value: "Rucksäcke für Wanderungen im großen Vergleich", length: 45, pixelWidth: 400, valid: true, violations: [], round: 1, selected: true }],
    },
  ],
};
const FOCUSABLE = "button, [href], input, select, textarea, [tabindex]:not([tabindex='-1']), [contenteditable='true']";

let core: MockCore;

beforeEach(async () => {
  core = new MockCore();
  core.handlers.set("ai.suggestDetail", () => structuredClone(DETAIL));
  core.handlers.set("detail.serpMeasure", () => ({ rows: [] }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setLanguage("en");
    await setAiPreview(true);
  });
  useLayout.setState({ ...normalizeUiState({ version: 2, state: {} }, 1440, 900), loaded: true });
  useTabs.setState({ active: "AI Suggestions" });
  useDetailSelection.getState().setSelection({ urlIds: [2], focus: 2 });
});

afterEach(() => {
  cleanup();
  setClient(null);
  useDetailSelection.getState().setSelection({ urlIds: [] });
  useLayout.setState({ ...normalizeUiState({ version: 2, state: {} }, 1440, 900), loaded: false });
});

const region = () => screen.getByRole("complementary", { name: /^(Review AI suggestions|KI-Vorschläge prüfen)$/ });

describe("eingeklappter Prüfbereich", () => {
  // spec: AI-076 [M4]
  // Nachtrag 09.12.2026, Kriterium 2: Eingeklappt genau ein fokussierbares Element im Prüfbereich, die Schaltfläche
  // „Ausklappen“ („Expand“) mit `aria-expanded = false`; Deutsch und Englisch.
  it("zeigt eingeklappt nur die Schaltfläche Ausklappen", async () => {
    render(<SuggestionsReviewHost />);
    expect(await screen.findByRole("heading", { name: "Review suggestions" })).toBeTruthy();
    const collapse = within(region()).getByRole("button", { name: "Collapse" });
    expect(collapse.getAttribute("aria-expanded")).toBe("true");
    fireEvent.click(collapse);

    const aside = region();
    expect(aside.getAttribute("data-open")).toBe("false");
    const focusable = [...aside.querySelectorAll<HTMLElement>(FOCUSABLE)];
    expect(focusable).toHaveLength(1);
    const expand = within(aside).getByRole("button", { name: "Expand" });
    expect(focusable[0]).toBe(expand);
    expect(expand.getAttribute("aria-expanded")).toBe("false");
    expect(expand.textContent).toBe("");
    expect(document.activeElement).toBe(expand);
    expect(within(aside).queryByRole("heading")).toBeNull();
    expect(within(aside).queryByRole("button", { name: "Generate suggestions…" })).toBeNull();
    expect(within(aside).queryByRole("status")).toBeNull();
    expect(aside.textContent).toBe("");

    await act(async () => {
      await setLanguage("de");
    });
    expect(within(region()).getByRole("button", { name: "Ausklappen" }).getAttribute("aria-expanded")).toBe("false");
    expect(region().querySelectorAll(FOCUSABLE)).toHaveLength(1);

    fireEvent.click(within(region()).getByRole("button", { name: "Ausklappen" }));
    expect(region().getAttribute("data-open")).toBe("true");
    expect(within(region()).getByRole("heading", { name: "Vorschläge prüfen" })).toBeTruthy();
    expect(document.activeElement).toBe(within(region()).getByRole("button", { name: "Einklappen" }));
  });

  // spec: AI-076 [M4]
  // Nachtrag 09.12.2026, Kriterium 3: Der Zustand steht in der UI-Zustandsdatei des Kerns (je Installation) und gilt nach
  // einem Neustart (neuer UI-Zustand aus der Datei) weiter; „Ausklappen“ speichert wieder `open = true`.
  it("merkt den Zustand in der UI-Zustandsdatei und stellt ihn nach einem Neustart wieder her", async () => {
    const view = render(<SuggestionsReviewHost />);
    fireEvent.click(await within(region()).findByRole("button", { name: "Collapse" }));
    await act(async () => {
      await useLayout.getState().flush();
    });
    const saved = structuredClone(core.uiState);
    expect((saved.state as Record<string, unknown>)[REVIEW_LAYOUT_KEY]).toEqual({ open: false });
    view.unmount();

    // Neustart: der UI-Zustand wird aus der gespeicherten Datei neu aufgebaut.
    useLayout.setState({ ...normalizeUiState({ version: 2, state: {} }, 1440, 900), loaded: false });
    expect(reviewOpen(useLayout.getState().sections)).toBe(true);
    useLayout.setState({ ...normalizeUiState(saved, 1440, 900), loaded: true });
    render(<SuggestionsReviewHost />);
    expect(region().getAttribute("data-open")).toBe("false");
    expect(within(region()).getByRole("button", { name: "Expand" })).toBeTruthy();

    fireEvent.click(within(region()).getByRole("button", { name: "Expand" }));
    await act(async () => {
      await useLayout.getState().flush();
    });
    expect((core.uiState.state as Record<string, unknown>)[REVIEW_LAYOUT_KEY]).toEqual({ open: true });
  });

  // spec: AI-076 [M4]
  // Ohne gespeicherten Zustand (neue Installation) und bei unlesbarem Abschnitt ist der Bereich ausgeklappt.
  it("ist ohne gültigen gespeicherten Zustand ausgeklappt", () => {
    expect(reviewOpen({})).toBe(true);
    expect(reviewOpen({ [REVIEW_LAYOUT_KEY]: "kaputt" })).toBe(true);
    expect(reviewOpen({ [REVIEW_LAYOUT_KEY]: { open: true } })).toBe(true);
    expect(reviewOpen({ [REVIEW_LAYOUT_KEY]: { open: false } })).toBe(false);
  });
});
