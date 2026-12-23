// M4-BILD: Option „Externe Bilder einbeziehen“ (08 AI-026, K4-109): Standard aus, schreibt `ai.images.include_external`.
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { ExternalImagesSetting } from "./ExternalImages";

afterEach(async () => {
  cleanup();
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Option „Externe Bilder einbeziehen“", () => {
  // spec: AI-026
  it("ist aus, bis der Nutzer sie einschaltet", async () => {
    await act(async () => {
      await setLanguage("de");
    });
    const set = vi.fn();
    const value = { draft: { get: () => undefined, set } } as unknown as ConfigContextValue;
    render(<ConfigProvider value={value}><ExternalImagesSetting /></ConfigProvider>);
    const box = screen.getByRole("checkbox", { name: "Externe Bilder einbeziehen" });
    expect(box).not.toBeChecked();
    fireEvent.click(box);
    await waitFor(() => expect(set).toHaveBeenCalledWith("ai.images.include_external", true));
  });
});
