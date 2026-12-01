// M4-N01 C15 (08 AI-070, Nachtrag 28.11.2026, K4-35, „Eingabe in der App“): Kandidatenzahl 1–5, Reparaturrunden 0–3 und je
// Regel (1)–(6) ein Schalter auf der Konfigurationsseite „KI“; Regel (2) sichtbar, an, nicht bedienbar; Werte außerhalb des
// Bereichs mit Feldangabe abgelehnt und nicht gespeichert. Fixture: Entwurf `ai.suggestions` in der Form des Profils (B16).
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setLanguage } from "../../../i18n";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { SuggestionOptions } from "./SuggestionOptions";

function draftContext(values: Record<string, unknown>) {
  const set = vi.fn((path: string, v: unknown) => {
    values[path] = v;
  });
  const draft = { get: (path: string) => values[path], set };
  return { value: { draft } as unknown as ConfigContextValue, set };
}

const PROFILE = { title: true, meta: false, candidates: 3, repair_rounds: 2, rules: { length: true, pixel_width: true, duplicates: true, format: true, language: true, style: true } };

afterEach(async () => {
  cleanup();
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Optionen der Vorschläge", () => {
  // spec: AI-070 [M4]
  it("Kandidatenzahl 2, Reparaturrunden 0 und Regel (5) aus landen im Entwurf; übrige Felder bleiben", async () => {
    await act(async () => {
      await setLanguage("de");
    });
    const ctx = draftContext({ "ai.suggestions": { ...PROFILE } });
    render(<ConfigProvider value={ctx.value}><SuggestionOptions /></ConfigProvider>);
    const candidates = screen.getByRole("textbox", { name: "Kandidaten je URL und Element (1–5)" });
    expect(candidates).toHaveValue("3");
    fireEvent.change(candidates, { target: { value: "2" } });
    expect(ctx.set).toHaveBeenLastCalledWith("ai.suggestions", expect.objectContaining({ candidates: 2, title: true }));
    fireEvent.change(screen.getByRole("textbox", { name: "Reparaturrunden der Validierung (0–3)" }), { target: { value: "0" } });
    expect(ctx.set).toHaveBeenLastCalledWith("ai.suggestions", expect.objectContaining({ candidates: 2, repair_rounds: 0 }));
    fireEvent.click(screen.getByRole("switch", { name: "(5) Sprache gleich Seitensprache" }));
    expect(ctx.set).toHaveBeenLastCalledWith("ai.suggestions", expect.objectContaining({ rules: expect.objectContaining({ language: false, pixel_width: true }) }));
  });

  // spec: AI-070 [M4]
  it("Kandidatenzahl 6 und Reparaturrunden 4 werden mit Feldangabe abgelehnt und nicht gespeichert", () => {
    const ctx = draftContext({ "ai.suggestions": { ...PROFILE } });
    render(<ConfigProvider value={ctx.value}><SuggestionOptions /></ConfigProvider>);
    const candidates = screen.getByRole("textbox", { name: "Candidates per URL and element (1–5)" });
    fireEvent.change(candidates, { target: { value: "6" } });
    expect(candidates).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByText("Please enter a whole number from 1 to 5.")).toBeInTheDocument();
    const rounds = screen.getByRole("textbox", { name: "Repair rounds of the validation (0–3)" });
    fireEvent.change(rounds, { target: { value: "4" } });
    expect(rounds).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByText("Please enter a whole number from 0 to 3.")).toBeInTheDocument();
    expect(ctx.set).not.toHaveBeenCalled();
  });

  // spec: AI-070 [M4]
  // spec: UI-004 [M4]
  // 05 UI-004, Nachtrag 01.12.2026 (K4-106; vorher sechs Schalter): Regel (6) „Stil- und Markenregeln“ (AI-077, 1.2) ist in 1.1
  // ausgeblendet; die übrigen fünf behalten ihre Nummer.
  it("fünf Regelschalter in der Reihenfolge aus AI-075 (Regel (6) in 1.1 ausgeblendet); Regel (2) an und nicht bedienbar; Standard ohne Profilwerte", () => {
    const ctx = draftContext({});
    render(<ConfigProvider value={ctx.value}><SuggestionOptions /></ConfigProvider>);
    const group = screen.getByRole("group", { name: "Validation rules" });
    const switches = within(group).getAllByRole("switch");
    expect(switches.map((s) => s.closest("label")!.textContent)).toEqual([
      "(1) Character length",
      "(2) Pixel width",
      "(3) Duplicates",
      "(4) Placeholders, line breaks and quotation marks",
      "(5) Language matches the page language",
    ]);
    for (const s of switches) expect(s).toBeChecked();
    expect(switches[1]).toBeDisabled();
    fireEvent.click(switches[1]!);
    expect(ctx.set).not.toHaveBeenCalled();
    expect(screen.getByRole("textbox", { name: "Candidates per URL and element (1–5)" })).toHaveValue("3");
    expect(screen.getByRole("textbox", { name: "Repair rounds of the validation (0–3)" })).toHaveValue("2");
  });
});

describe("Regel (6) in 1.1 (K4-106)", () => {
  // spec: UI-004 [M4]
  // spec: AI-077
  // 05 UI-004, Nachtrag 01.12.2026 (K4-106): Regel (6) ist nicht angeboten; ein gespeicherter Wert bleibt im Profil unverändert.
  it("zeigt Regel (6) nicht und lässt ihren gespeicherten Wert unberührt", () => {
    const ctx = draftContext({ "ai.suggestions": { ...PROFILE, rules: { ...PROFILE.rules, style: false } } });
    render(<ConfigProvider value={ctx.value}><SuggestionOptions /></ConfigProvider>);
    const group = screen.getByRole("group", { name: "Validation rules" });
    expect(within(group).queryByText(/^\(6\)/)).toBeNull();
    fireEvent.click(within(group).getAllByRole("switch")[0]!);
    expect(ctx.set).toHaveBeenCalledWith("ai.suggestions", expect.objectContaining({ rules: expect.objectContaining({ style: false, length: false }) }));
  });
});
