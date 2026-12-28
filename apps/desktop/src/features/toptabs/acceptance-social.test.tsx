// Unabhängige Abnahme „Tab Social und vier neue Prüfungen“ (Oberfläche): Lage des Tabs (03 TECH-320, 05 UI-004), Namen der
// Filter und Spalten in Deutsch und Englisch (UI-121), Hinweis bei fehlender Voraussetzung (TECH-320, UI-006) und die
// Einstellungen (TECH-320, TECH-323). Grundlage allein die Spec.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { getT, setLanguage } from "../../i18n";
import { columnLabel, filterLabel, tabLabel } from "../../i18n/canon";
import { createClient, setClient } from "../../ipc/client";
import type { TabInfo } from "../../ipc/gen/TabInfo";
import { MockCore } from "../../ipc/transport/mock";
import { useSession } from "../../state/session";
import { groupOf, groupTabs, useTabs } from "../../state/tabs";
import { flushUiState } from "../../state/uistate";
import { ConfigHost } from "../config/frame/ConfigHost";
import { closeConfig, openConfig } from "../config/frame/store";
import { installConfigCore, type FakeConfigCore } from "../config/frame/testing";
import { tableFixture } from "../table/fixtures/core";
import { UpperTable } from "../table/UpperTable";
import { TopTabs } from "./TopTabs";

const FILTERS: [tab: string, id: string, template?: string][] = [
  ["Social", "Open Graph Missing"],
  ["Social", "Open Graph Incomplete"],
  ["Social", "Open Graph Relative URL"],
  ["Social", "Twitter Card Missing"],
  ["Social", "Twitter Card Invalid Type"],
  ["Social", "Twitter Card Incomplete"],
  ["Social", "Social Image Not 200"],
  ["Social", "Social Image Unsupported Format"],
  ["Social", "Social Image Below Minimum Size"],
  ["Social", "Social Image Below Recommended Size"],
  ["Social", "Social Image Over 5 MB", "Social Image Over {social.image_max_bytes} MB"],
  ["Images", "Missing Title Attribute"],
  ["Hreflang", "Self Reference Only"],
  ["Hreflang", "Hreflang Language Differs From HTML Lang"],
  ["Links", "Pages With Empty Anchor Tags"],
];
const COLUMNS = [
  "OG Title", "OG Description", "OG Type", "OG URL", "OG Image", "OG Image Width", "OG Image Height", "OG Site Name", "OG Locale",
  "Twitter Card", "Twitter Title", "Twitter Description", "Twitter Image", "Twitter Site", "Social Image Status Code",
  "Social Image Content Type", "Social Image Size", "Social Image Dimensions (WxH)", "Missing OG Properties",
  "Missing Card Properties", "HTML Lang", "Hreflang Self Code", "Empty Anchor Tags", "Title Attribute",
];

afterEach(async () => {
  act(() => closeConfig());
  await flushUiState();
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null });
  await setLanguage("en");
});

describe("Tab, Filter und Spalten", () => {
  const off = { kind: "needsConfig", key: "extraction.social" } as const;
  const filter = (id: string, state: TabInfo["filters"][number]["state"]) => ({ id, labelTemplate: id, params: {}, count: null, state });
  const info = (id: string, defaultOrder: number, state: TabInfo["filters"][number]["state"]) =>
    ({ id, defaultOrder, detailCapable: true, filters: [filter("All", state), filter("Open Graph Missing", state)] }) as unknown as TabInfo;
  const catalog = [info("Internal", 0, { kind: "ready" }), info("Images", 1, { kind: "ready" }), info("Structured Data", 2, { kind: "ready" }), info("Social", 3, off)];

  beforeEach(() => {
    const fx = tableFixture();
    fx.core.handlers.set("catalog.tabs", () => catalog);
    fx.core.handlers.set("catalog.filterCounts", () => ({ version: 1, filters: catalog.flatMap((t) => t.filters.map((f) => ({ tab: t.id, filter: f }))) }));
    setClient(createClient(fx.core.transport()));
    useTabs.setState({ catalog: [], order: [], hidden: [], active: "Internal", queries: {}, loaded: false, focusId: undefined, focusRequest: 0, error: null });
  });

  // spec: TECH-320
  // spec: UI-004
  // acceptance: independent
  it("der Tab steht in der Gruppe „Inhalte“ direkt nach „Structured Data“", async () => {
    expect(groupOf("Social")).toBe("content");
    await useTabs.getState().load();
    expect(groupTabs(useTabs.getState().order, "content")).toEqual(["Images", "Structured Data", "Social"]);
    act(() => useTabs.getState().select("Social"));
    render(<TopTabs />);
    const names = (await screen.findAllByRole("tab")).map((t) => t.textContent);
    expect(names.slice(-2)).toEqual(["Structured Data", "Social"]);
  });

  // spec: TECH-320
  // spec: UI-006
  // spec: UI-121
  // acceptance: independent
  it.each([
    ["de", /Social-Metadaten erfassen/],
    ["en", /social metadata/i],
  ])("bei ausgeschalteter Erfassung nennt der leere Tab die Einstellung (%s)", async (lang, hint) => {
    await setLanguage(lang);
    await useTabs.getState().load();
    act(() => useTabs.getState().select("Social"));
    const { container } = render(<UpperTable />);
    await waitFor(() => expect(container.querySelector('[data-empty-state="FEATURE_DISABLED(extraction.social)"]')).not.toBeNull());
    expect(container.querySelector("[data-empty-state]")!.textContent).toMatch(hint);
  });

  // spec: UI-121
  // spec: TECH-321
  // spec: TECH-322
  // spec: TECH-323
  // spec: ONPAGE-182
  // spec: TECH-090
  // spec: TECH-091
  // spec: TECH-147
  // acceptance: independent
  it("jeder neue Filter heißt englisch wie in der Spec und hat einen deutschen Namen", async () => {
    await setLanguage("en");
    for (const [, id, template] of FILTERS) expect(filterLabel(getT(), { id, labelTemplate: template ?? id })).toBe(id);
    await setLanguage("de");
    const german = FILTERS.map(([, id, template]) => filterLabel(getT(), { id, labelTemplate: template ?? id }));
    german.forEach((label, i) => {
      expect(label, FILTERS[i]![1]).not.toBe(FILTERS[i]![1]);
      expect(label).not.toMatch(/[{}]|^filter-/);
    });
    expect(new Set(german).size).toBe(german.length);
  });

  // spec: TECH-323
  // spec: UI-121
  // acceptance: independent
  it("der Name des Größenfilters folgt dem eingestellten Wert in beiden Sprachen", async () => {
    const at = (n: string) => filterLabel(getT(), { id: `Social Image Over ${n} MB`, labelTemplate: "Social Image Over {social.image_max_bytes} MB" });
    for (const lang of ["en", "de"]) {
      await setLanguage(lang);
      expect(at("5")).toMatch(/\b5\sMB/);
      expect(at("2")).toMatch(/\b2\sMB/);
    }
  });

  // spec: TECH-320
  // spec: UI-121
  // acceptance: independent
  it("Tab und Spalten haben in beiden Sprachen einen Namen, englisch den kanonischen", async () => {
    await setLanguage("en");
    expect(tabLabel(getT(), "Social")).toBe("Social");
    for (const c of COLUMNS) expect(columnLabel(getT(), c)).toBe(c);
    await setLanguage("de");
    expect(tabLabel(getT(), "Social")).toMatch(/Social/);
    const german = COLUMNS.map((c) => columnLabel(getT(), c));
    expect(german.every((c) => c.trim() !== "" && !/[{}]|^column-/.test(c))).toBe(true);
    expect(new Set(german).size).toBe(german.length);
  });
});

describe("Einstellungen", () => {
  let fake: FakeConfigCore;
  async function open(lang: "de" | "en") {
    const core = new MockCore();
    fake = installConfigCore(core);
    setClient(createClient(core.transport("main")));
    await setLanguage(lang);
    render(<ConfigHost />);
    act(() => openConfig({}));
    return screen.findByRole("dialog");
  }
  const page = (dialog: HTMLElement, name: string) => fireEvent.click(within(dialog).getByRole("button", { name }));

  // spec: TECH-320
  // spec: UI-121
  // acceptance: independent
  it("Spider › Extraktion hat beide Schalter, Standard an, und speichert sie", async () => {
    const dialog = await open("de");
    page(dialog, "Extraktion");
    const capture = await within(dialog).findByRole("switch", { name: /Social-Metadaten erfassen/ });
    const images = within(dialog).getByRole("switch", { name: /Social-Bilder prüfen/ });
    expect(capture).toBeChecked();
    expect(images).toBeChecked();
    fireEvent.click(images);
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await waitFor(() => expect(fake.setCalls).toHaveLength(1));
    expect(fake.config.extraction).toMatchObject({ social: true, social_images: false });
  });

  // spec: UI-121
  // acceptance: independent
  it("die Schalter sind auf Englisch benannt, ohne deutschen Text", async () => {
    const dialog = await open("en");
    page(dialog, "Extraction");
    const names = (await within(dialog).findAllByRole("switch", { name: /social/i })).map((c) => c.getAttribute("aria-label") ?? c.closest("label")?.textContent ?? "");
    expect(names).toHaveLength(2);
    for (const n of names) expect(n).not.toMatch(/erfassen|prüfen|config-/);
  });

  // spec: TECH-323
  // acceptance: independent
  it("Voreinstellungen zeigen die vier Grenzwerte mit den Standardwerten der Spec", async () => {
    const dialog = await open("de");
    page(dialog, "Voreinstellungen");
    const input = (path: string) => dialog.querySelector<HTMLInputElement>(`[data-setting-anchor="${path}"] input`);
    await waitFor(() => expect(input("social.image_min_px")).not.toBeNull());
    const value = (path: string) => input(path)?.value;
    expect(value("social.image_min_px")).toBe("200");
    expect(value("social.image_recommended_width")).toBe("1200");
    expect(value("social.image_recommended_height")).toBe("630");
    expect(value("social.image_max_bytes")).toBe(String(5 * 1024 * 1024));
  });
});
