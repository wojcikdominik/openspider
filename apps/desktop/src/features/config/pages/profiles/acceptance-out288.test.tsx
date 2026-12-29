// acceptance: independent
// Unabhängige Abnahme OUT-288 (Oberfläche): „Speichern unter…“ bietet TOML und JSON an (Standard TOML), „Exportieren als JSON“
// steht im Menü Konfiguration → Profile, „Laden…“ nimmt beide Endungen, und der Dialog sagt, dass Kommentare verloren gehen.
// Erwartungen allein aus docs/spec/06-output-ops.md (OUT-220, OUT-288).
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { makeT, setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { ProfileExportArgs } from "../../../../ipc/gen/ProfileExportArgs";
import { MockCore } from "../../../../ipc/transport/mock";
import { useSession } from "../../../../state/session";
import { runAction } from "../../../../ui/actions";
import { flattenItems, buildMenuModel } from "../../../../ui/menu/build";
import { mainMenuContributions } from "../../../../ui/menu/contributions/main";
import { ConfigHost } from "../../frame/ConfigHost";
import { getPath, setPath, type ConfigJson } from "../../frame/model";
import { closeConfig, openConfig } from "../../frame/store";
import { defaultConfig, installConfigCore, type FakeConfigCore } from "../../frame/testing";

let core: MockCore;
let fake: FakeConfigCore;
let exported: ProfileExportArgs[];
let imported: { path: string }[];

beforeEach(async () => {
  core = new MockCore();
  fake = installConfigCore(core);
  fake.profiles.set("Kunde", defaultConfig());
  exported = [];
  imported = [];
  core.handlers.set("profile.export", (args) => { exported.push(args as ProfileExportArgs); });
  core.handlers.set("profile.import", (args) => {
    imported.push(args as { path: string });
    return { name: "Neu", isDefault: false, modifiedAt: "2026-12-29T00:00:00.000Z", path: "/profiles/Neu.osconfig" };
  });
  setClient(createClient(core.transport("main")));
  await setLanguage("de");
  useSession.setState({ crawl: null });
  render(<ConfigHost />);
});
afterEach(() => {
  act(() => closeConfig());
  cleanup();
});

async function openProfiles() {
  act(() => openConfig({ anchor: "profiles" }));
  const dialog = await screen.findByRole("dialog", { name: "Crawl-Konfiguration" });
  await within(dialog).findByRole("button", { name: /Kunde.*als JSON/ });
  return within(dialog);
}

const jsonChoice = (d: ReturnType<typeof within>) => d.getByRole("radio", { name: /JSON/ }) as HTMLInputElement;
const tomlChoice = (d: ReturnType<typeof within>) => d.getByRole("radio", { name: /TOML/ }) as HTMLInputElement;
/** Trägt den Zielpfad ein und schreibt. Die Schaltfläche des Schreibschritts ist die letzte mit diesem Namen. */
function exportTo(d: ReturnType<typeof within>, path: string) {
  fireEvent.change(d.getByRole("textbox", { name: "Zielpfad" }), { target: { value: path } });
  fireEvent.click(d.getAllByRole("button", { name: "Exportieren" }).at(-1)!);
}

// spec: OUT-288
it("bietet beim Schreiben beide Formate an, Standard TOML", async () => {
  const d = await openProfiles();
  fireEvent.click(d.getByRole("button", { name: "Profil Kunde exportieren" }));
  expect(tomlChoice(d).checked).toBe(true);
  expect(jsonChoice(d).checked).toBe(false);
  expect(d.queryByText(/Kommentare/)).toBeNull();
  exportTo(d, "/ziel/kunde.osconfig");
  await waitFor(() => expect(exported).toHaveLength(1));
  expect(exported[0]).toMatchObject({ name: "Kunde", path: "/ziel/kunde.osconfig" });
});

// spec: OUT-288
it("„als JSON“ schreibt eine .osconfig.json und sagt, dass Kommentare verloren gehen", async () => {
  const d = await openProfiles();
  fireEvent.click(d.getByRole("button", { name: /Kunde.*als JSON/ }));
  expect(jsonChoice(d).checked).toBe(true);
  expect(d.getByText(/Kommentare/)).toBeTruthy();
  exportTo(d, "/ziel/kunde.osconfig.json");
  await waitFor(() => expect(exported).toHaveLength(1));
  expect(exported[0]!.path).toBe("/ziel/kunde.osconfig.json");
});

// Auswahl und Zielname dürfen sich nie widersprechen: Der Kern richtet sich nach der Endung.
// spec: OUT-288
it("hält Formatwahl und Endung zusammen, auch ohne Endung und nach einem Wechsel", async () => {
  const d = await openProfiles();
  fireEvent.click(d.getByRole("button", { name: /Kunde.*als JSON/ }));
  exportTo(d, "/ziel/ohne-endung");
  await waitFor(() => expect(exported).toHaveLength(1));
  expect(exported[0]!.path).toMatch(/^\/ziel\/ohne-endung.*\.json$/);
  fireEvent.click(tomlChoice(d));
  exportTo(d, "/ziel/zweite");
  await waitFor(() => expect(exported).toHaveLength(2));
  expect(exported[1]!.path).toMatch(/^\/ziel\/zweite(?!.*\.json$)/);
});

/** Die Profilseite selbst; der Knopf in der Navigation trägt dieselbe Kennung. */
const profilesPage = (dialog: HTMLElement) => dialog.querySelector<HTMLElement>('section[data-page-id="profiles"]');

// spec: OUT-288
// spec: OUT-220
it.each([["TOML", "/ziel/stand.osconfig"], ["JSON", "/ziel/stand.osconfig.json"]] as const)("„Speichern unter…“ schreibt den Stand des Dialogs als %s, ohne gespeichertes Profil", async (format, path) => {
  fake.profiles.clear();
  const before = structuredClone(fake.config);
  expect(getPath(before, "speed.threads")).not.toBe(7);
  act(() => openConfig({ anchor: "speed.threads" }));
  const dialog = await screen.findByRole("dialog", { name: "Crawl-Konfiguration" });
  const threads = await waitFor(() => {
    const input = dialog.querySelector<HTMLInputElement>('[data-setting-anchor="speed.threads"] input');
    expect(input).not.toBeNull();
    return input!;
  });
  fireEvent.change(threads, { target: { value: "7" } });
  fireEvent.blur(threads);
  fireEvent.click(within(within(dialog).getByRole("navigation")).getByRole("button", { name: "Profile" }));
  const page = await waitFor(() => {
    const found = profilesPage(dialog);
    expect(found).not.toBeNull();
    return found!;
  });
  const d = within(page);
  expect(d.queryByRole("radio")).toBeNull();
  fireEvent.click(d.getByRole("button", { name: /^Speichern unter/ }));

  expect(d.getAllByRole("radio")).toHaveLength(2);
  expect(tomlChoice(d).checked).toBe(true);
  expect(jsonChoice(d).checked).toBe(false);
  fireEvent.click(jsonChoice(d));
  expect(jsonChoice(d).checked).toBe(true);
  expect(tomlChoice(d).checked).toBe(false);
  if (format === "TOML") {
    fireEvent.click(tomlChoice(d));
    expect(tomlChoice(d).checked).toBe(true);
  }
  exportTo(d, path);
  await waitFor(() => expect(exported).toHaveLength(1));
  expect(exported[0]!.path).toBe(path);
  // Geschrieben wird die ganze Konfiguration aus dem Dialog, auch die noch nicht angewendete Änderung.
  const written = exported[0]!.config?.config as ConfigJson;
  expect(written).toEqual(setPath(before, "speed.threads", 7));
  // Es entsteht nebenbei kein Profil, und angewendet wird erst mit OK.
  expect(fake.profiles.size).toBe(0);
  expect(fake.setCalls).toHaveLength(0);
  expect(fake.config).toEqual(before);
});

// spec: OUT-288
it.each(["/quelle/profil.osconfig", "/quelle/profil.osconfig.json"])("lädt %s über denselben Weg", async (path) => {
  const d = await openProfiles();
  fireEvent.change(d.getByRole("textbox", { name: /\.osconfig oder \.osconfig\.json/ }), { target: { value: path } });
  fireEvent.click(d.getByRole("button", { name: "Importieren" }));
  await waitFor(() => expect(imported).toEqual([expect.objectContaining({ path })]));
});

describe("Menü", () => {
  // spec: OUT-288
  // spec: UI-002
  it.each([["mac", "de", /JSON/], ["win", "de", /JSON/], ["mac", "en", /JSON/]] as const)("Konfiguration → Profile enthält „Exportieren als JSON“ (%s, %s)", async (platform, lang, label) => {
    await act(async () => { await setLanguage(lang); });
    const contributions = mainMenuContributions({ recent: [], mode: "spider", mcpRunning: false, mcpAutostart: false });
    const model = buildMenuModel(contributions, { platform, lang, t: makeT(lang), ctx: {}, native: true });
    const config = model.menus.find((m) => m.id === "config")!;
    const hits = flattenItems(config.items).filter((i) => label.test(i.label));
    expect(hits).toHaveLength(1);
    expect(hits[0]!.enabled).toBe(true);
    if (lang === "de") expect(hits[0]!.label.replace(/[….]+$/, "")).toBe("Exportieren als JSON");
  });

  // spec: OUT-288
  // spec: UI-002
  it.each(["mac", "win"] as const)("jeder Eintrag unter Konfiguration → Profile führt auf die Profilseite (%s)", async (platform) => {
    const contributions = mainMenuContributions({ recent: [], mode: "spider", mcpRunning: false, mcpAutostart: false });
    const model = buildMenuModel(contributions, { platform, lang: "de", t: makeT("de"), ctx: {}, native: true });
    const submenu = model.menus.find((m) => m.id === "config")!.items.find((i) => i.kind === "submenu" && i.label === "Profile")!;
    const entries = flattenItems(submenu.items!).filter((i) => i.kind !== "separator");
    // UI-002 nennt fünf Einträge, OUT-288 ergänzt „Exportieren als JSON“.
    expect(entries).toHaveLength(6);

    // Gegenprobe: Ohne Ziel öffnet der Dialog eine andere Seite.
    act(() => openConfig());
    const start = await screen.findByRole("dialog", { name: "Crawl-Konfiguration" });
    await waitFor(() => expect(start.querySelector("section[data-page-id]")).not.toBeNull());
    expect(profilesPage(start)).toBeNull();

    for (const entry of entries) {
      act(() => closeConfig());
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      expect(entry.enabled, entry.label).toBe(true);
      let handled = false;
      act(() => { handled = runAction(entry.action!, { source: "menu" }); });
      expect(handled, entry.label).toBe(true);
      const dialog = await screen.findByRole("dialog", { name: "Crawl-Konfiguration" });
      await waitFor(() => expect(profilesPage(dialog), entry.label).not.toBeNull());
      expect(within(within(dialog).getByRole("navigation")).getByRole("button", { name: "Profile" }), entry.label).toHaveAttribute("aria-current", "page");
    }
  });
});
