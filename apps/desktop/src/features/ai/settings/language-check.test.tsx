// Einstellung „Lokale Vorprüfung“ (08 AI-057): Standard an mit 0,95, schreibt `ai.language_check`.
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { LanguageCheckSetting } from "./LanguageCheck";

afterEach(async () => {
  cleanup();
  await act(async () => {
    await setLanguage("en");
  });
});

async function open(lang: "de" | "en", values: Record<string, unknown> = {}) {
  await act(async () => {
    await setLanguage(lang);
  });
  const set = vi.fn();
  const value = { draft: { get: (path: string) => values[path], set } } as unknown as ConfigContextValue;
  render(<ConfigProvider value={value}><LanguageCheckSetting /></ConfigProvider>);
  return set;
}

describe("Einstellung „Lokale Vorprüfung“", () => {
  // spec: AI-057
  it("ist an mit 0,95; Abwahl und Mindestkonfidenz landen im Entwurf", async () => {
    const set = await open("de");
    const box = screen.getByRole("checkbox", { name: "Seitensprache zuerst lokal prüfen" });
    expect(box).toBeChecked();
    fireEvent.click(box);
    expect(set).toHaveBeenLastCalledWith("ai.language_check.enabled", false);
    const field = screen.getByRole<HTMLInputElement>("textbox", { name: "Mindestkonfidenz (0 bis 1)" });
    expect(field.value).toBe("0,95");
    fireEvent.change(field, { target: { value: "0,9" } });
    expect(set).toHaveBeenLastCalledWith("ai.language_check.min_confidence", 0.9);
  });

  // spec: AI-057
  it("nimmt nur Zahlen von 0 bis 1 an und meldet andere am Feld", async () => {
    const set = await open("en");
    const field = screen.getByRole<HTMLInputElement>("textbox", { name: "Minimum confidence (0 to 1)" });
    for (const value of ["1.1", "-0.5", "abc", ""]) {
      fireEvent.change(field, { target: { value } });
      expect(field.value).toBe(value);
      expect(screen.getByText("Enter a number from 0 to 1.")).toBeTruthy();
    }
    expect(set).not.toHaveBeenCalled();
    fireEvent.change(field, { target: { value: "1" } });
    expect(set).toHaveBeenLastCalledWith("ai.language_check.min_confidence", 1);
    expect(screen.queryByText("Enter a number from 0 to 1.")).toBeNull();
  });

  // spec: AI-057
  it("ausgeschaltet ist die Mindestkonfidenz gesperrt", async () => {
    await open("en", { "ai.language_check.enabled": false, "ai.language_check.min_confidence": 0.8 });
    const field = screen.getByRole<HTMLInputElement>("textbox", { name: "Minimum confidence (0 to 1)" });
    expect(field).toBeDisabled();
    expect(field.value).toBe("0.8");
  });
});
