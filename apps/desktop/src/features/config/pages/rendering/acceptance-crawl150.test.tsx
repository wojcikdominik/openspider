// Unabhängige Abnahme CRAWL-150, Seite „Spider › Rendering“: Warte-Strategie wählen, ausgegrautes AJAX-Feld mit Tooltip, Wertebereiche mit
// Meldung, Änderung in der Pause (CRAWL-126). Quelle: 01-crawl.md, CRAWL-150 mit Klarstellung vom 29.12.2026.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { CrawlStatus } from "../../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../../ipc/transport/mock";
import { useSession } from "../../../../state/session";
import { ConfigHost } from "../../frame/ConfigHost";
import { closeConfig, openConfig } from "../../frame/store";
import { installConfigCore, withConfig, type FakeConfigCore } from "../../frame/testing";

const EN = { dialog: "Crawl configuration", fixed: "Fixed time (AJAX timeout)", idle: "Until the page is quiet (network idle)", ajax: "AJAX timeout", window: "Quiet window", max: "Wait at most", ignore: "Stop counting open requests after" };
const DE = { dialog: "Crawl-Konfiguration", fixed: "Feste Zeit (AJAX-Timeout)", idle: "Bis die Seite ruhig ist (Netzwerkruhe)", ajax: "AJAX-Timeout", window: "Ruhefenster", max: "Höchstens warten", ignore: "Offene Anfragen nicht mehr zählen nach" };

let fake: FakeConfigCore;
async function open(paths: Record<string, unknown> = {}, phase?: "running" | "paused", language: "en" | "de" = "en") {
  const core = new MockCore();
  fake = installConfigCore(core, withConfig(paths));
  if (phase) fake.mode = phase;
  setClient(createClient(core.transport("main")));
  await setLanguage(language);
  useSession.setState({ crawl: phase ? ({ crawlId: "c1", phase, mode: "spider", owner: { kind: "app", live: true, controllable: true } } as unknown as CrawlStatus) : null });
  render(<ConfigHost />);
  act(() => openConfig({ anchor: "rendering.wait_strategy" }));
  const dialog = await screen.findByRole("dialog", { name: (language === "de" ? DE : EN).dialog });
  await within(dialog).findByRole("radio", { name: (language === "de" ? DE : EN).idle });
  return dialog;
}
afterEach(async () => {
  act(() => closeConfig());
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null });
  await setLanguage("en");
});

const radio = (d: HTMLElement, name: string) => within(d).getByRole("radio", { name });
const field = (d: HTMLElement, name: string) => within(d).getByRole("textbox", { name }) as HTMLInputElement;
/** Tooltip des Feldes: der nächste `title` an oder über seiner Beschriftung. */
const tooltip = (input: HTMLInputElement) => input.labels![0]!.closest("[title]")?.getAttribute("title") ?? "";
const type = (el: HTMLElement, value: string) => fireEvent.change(el, { target: { value } });
const ok = (d: HTMLElement) => within(d).getByRole("button", { name: "OK" });

describe("Wait after load (CRAWL-150)", () => {
  // spec: CRAWL-150
  // acceptance: independent
  it("starts with the fixed time and the documented defaults", async () => {
    const d = await open();
    expect(radio(d, EN.fixed)).toBeChecked();
    expect(radio(d, EN.idle)).not.toBeChecked();
    expect(field(d, EN.ajax)).toBeEnabled();
    expect(tooltip(field(d, EN.ajax))).toBe("");
    expect([field(d, EN.window).value, field(d, EN.max).value, field(d, EN.ignore).value]).toEqual(["500", "10", "2"]);
  });

  for (const [language, text] of [["en", EN], ["de", DE]] as const) {
    // spec: CRAWL-150
    // acceptance: independent
    it(`greys out the AJAX timeout with a tooltip that names the strategy (${language})`, async () => {
      const d = await open({ "rendering.ajax_timeout_s": 7.5 }, undefined, language);
      fireEvent.click(radio(d, text.idle));
      await waitFor(() => expect(field(d, text.ajax)).toBeDisabled());
      expect(tooltip(field(d, text.ajax))).toContain(text.idle);
      for (const name of [text.window, text.max, text.ignore]) expect(field(d, name)).toBeEnabled();
      // Zurück zur festen Zeit: wieder bedienbar, ohne Tooltip, mit dem alten Wert.
      fireEvent.click(radio(d, text.fixed));
      await waitFor(() => expect(field(d, text.ajax)).toBeEnabled());
      expect(tooltip(field(d, text.ajax))).toBe("");
      expect(Number(field(d, text.ajax).value.replace(",", "."))).toBe(7.5);
    });
  }

  // spec: CRAWL-150
  // acceptance: independent
  it("saves the strategy with its values and leaves the AJAX timeout alone", async () => {
    const d = await open();
    fireEvent.click(radio(d, EN.idle));
    await waitFor(() => expect(field(d, EN.window)).toBeEnabled());
    type(field(d, EN.window), "800");
    type(field(d, EN.max), "20");
    type(field(d, EN.ignore), "3");
    fireEvent.click(ok(d));
    await waitFor(() => expect(fake.setCalls).toHaveLength(1));
    expect(fake.config.rendering).toMatchObject({ wait_strategy: "network_idle", idle_window_ms: 800, idle_max_s: 20, idle_ignore_open_s: 3, ajax_timeout_s: 5 });
  });

  // spec: CRAWL-150
  // acceptance: independent
  it.each([
    [EN.window, "99", 100, 5000],
    [EN.window, "5001", 100, 5000],
    [EN.max, "0", 1, 60],
    [EN.max, "61", 1, 60],
    [EN.ignore, "0", 1, 60],
    [EN.ignore, "61", 1, 60],
  ])("%s refuses %s and names the range", async (name, value, min, max) => {
    const d = await open({ "rendering.wait_strategy": "network_idle" });
    const input = field(d, name);
    expect(input).toHaveAccessibleDescription(new RegExp(`${min}\\D+${max.toString().replace("5000", "5[,.]?000")}`));
    type(input, value);
    await waitFor(() => expect(input).toBeInvalid(), { timeout: 3000 });
    type(input, String(max));
    await waitFor(() => expect(input).toBeValid(), { timeout: 3000 });
  });

  // spec: CRAWL-150
  // spec: CRAWL-126
  // spec: CRAWL-077
  // acceptance: independent
  it("can be switched while the crawl is paused, unlike the rendering mode", async () => {
    const d = await open({ "rendering.mode": "javascript" }, "paused");
    for (const mode of within(d.querySelector<HTMLElement>('[data-setting-anchor="rendering.mode"]')!).getAllByRole("radio")) expect(mode).toBeDisabled();
    fireEvent.click(radio(d, EN.idle));
    await waitFor(() => expect(field(d, EN.max)).toBeEnabled());
    fireEvent.click(ok(d));
    await waitFor(() => expect(fake.setCalls).toHaveLength(1));
    expect(fake.config.rendering).toMatchObject({ wait_strategy: "network_idle", mode: "javascript" });
  });

  // spec: CRAWL-150
  // spec: CRAWL-126
  // acceptance: independent
  it("is locked while the crawl is running", async () => {
    const d = await open({ "rendering.mode": "javascript" }, "running");
    expect(radio(d, EN.idle)).toBeDisabled();
    expect(radio(d, EN.fixed)).toBeDisabled();
    expect(field(d, EN.ajax)).toBeDisabled();
  });
});
