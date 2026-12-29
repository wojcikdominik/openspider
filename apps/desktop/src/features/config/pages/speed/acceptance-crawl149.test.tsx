// Unabhängige Abnahme CRAWL-149, Konfiguration › Geschwindigkeit, Gruppe „Nicht antwortende Hosts“: Vorgaben, Bereiche, Änderung in der
// Pause (CRAWL-126). Quelle: 01-crawl.md.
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

let fake: FakeConfigCore;
async function open(phase?: "running" | "paused") {
  const core = new MockCore();
  fake = installConfigCore(core, withConfig({}));
  if (phase) fake.mode = phase;
  setClient(createClient(core.transport("main")));
  await setLanguage("de");
  useSession.setState({ crawl: phase ? ({ crawlId: "c1", phase, mode: "spider", owner: { kind: "app", live: true, controllable: true } } as unknown as CrawlStatus) : null });
  render(<ConfigHost />);
  act(() => openConfig({ anchor: "speed.unresponsive.enabled" }));
  const dialog = await screen.findByRole("dialog", { name: "Crawl-Konfiguration" });
  await within(dialog).findByText("Nicht antwortende Hosts");
  return dialog;
}
afterEach(async () => {
  act(() => closeConfig());
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null });
  await setLanguage("en");
});

const anchor = (d: HTMLElement, key: string) => d.querySelector<HTMLElement>(`[data-setting-anchor="speed.unresponsive.${key}"]`)!;
const number = (d: HTMLElement, key: string) => within(anchor(d, key)).getByRole("textbox") as HTMLInputElement;
const toggle = (d: HTMLElement, key: string) => within(anchor(d, key)).getByRole(/checkbox|switch/.exec(anchor(d, key).innerHTML)?.[0] ?? "checkbox");
const NUMBERS = ["after_s", "min_failures", "probe_interval_s", "max_pause_min"];

describe("Nicht antwortende Hosts (CRAWL-149)", () => {
  // spec: CRAWL-149
  // acceptance: independent
  it("beginnt mit den Vorgaben der Spec", async () => {
    const d = await open();
    expect(toggle(d, "enabled")).toBeChecked();
    expect(toggle(d, "auto_resume")).toBeChecked();
    expect(NUMBERS.map((k) => number(d, k).value)).toEqual(["60", "5", "30", "30"]);
  });

  // spec: CRAWL-149
  // acceptance: independent
  it.each([["after_s", "9", "10"], ["after_s", "3601", "3600"], ["min_failures", "0", "1"], ["min_failures", "101", "100"], ["probe_interval_s", "0", "1"], ["probe_interval_s", "601", "600"]])("%s weist %s ab und nimmt %s an", async (key, bad, good) => {
    const d = await open();
    fireEvent.change(number(d, key), { target: { value: bad } });
    await waitFor(() => expect(number(d, key)).toBeInvalid(), { timeout: 3000 });
    fireEvent.change(number(d, key), { target: { value: good } });
    await waitFor(() => expect(number(d, key)).toBeValid(), { timeout: 3000 });
  });

  // spec: CRAWL-149
  // spec: CRAWL-126
  // acceptance: independent
  it("lässt sich in der Pause ändern, während des Crawls nicht", async () => {
    let d = await open("paused");
    fireEvent.change(number(d, "after_s"), { target: { value: "120" } });
    fireEvent.change(number(d, "max_pause_min"), { target: { value: "0" } });
    fireEvent.click(within(d).getByRole("button", { name: "OK" }));
    await waitFor(() => expect(fake.setCalls).toHaveLength(1));
    expect(fake.config.speed).toMatchObject({ unresponsive: { enabled: true, after_s: 120, min_failures: 5, auto_resume: true, probe_interval_s: 30, max_pause_min: 0 } });
    act(() => closeConfig());
    cleanup();
    d = await open("running");
    for (const key of NUMBERS) expect(number(d, key)).toBeDisabled();
    expect(toggle(d, "enabled")).toBeDisabled();
  });
});
