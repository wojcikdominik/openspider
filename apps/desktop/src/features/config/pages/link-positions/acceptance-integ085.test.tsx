// Unabhängige Abnahme INTEG-085, Seite „Konfiguration › Link-Positionen“: Regeln „Nicht verfolgen“ anlegen, ändern, ordnen und
// entfernen, Trefferzahl je Regel aus dem geöffneten Crawl, Fehlermeldungen des Kerns an der betroffenen Regel.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { CrawlConfigDto } from "../../../../ipc/gen/CrawlConfigDto";
import { MockCore } from "../../../../ipc/transport/mock";
import { ConfigHost } from "../../frame/ConfigHost";
import { closeConfig, openConfig } from "../../frame/store";
import { installConfigCore, withConfig, type FakeConfigCore } from "../../frame/testing";

interface Rule { name: string; positions: string[]; path_contains: string[]; allow_url: string; scope: "internal" | "all" }
const rule = (name: string, more: Partial<Rule> = {}): Rule => ({ name, positions: ["Footer"], path_contains: [], allow_url: "", scope: "internal", ...more });
const rulesOf = (dto: CrawlConfigDto) => ((dto.config as unknown as { link_positions: { exclude?: Rule[] } }).link_positions.exclude ?? []);

let fake: FakeConfigCore;
let core: MockCore;
/** Öffnet die Seite; `hits` antwortet auf die Vorschau. */
async function open(rules: Rule[], hits: (rules: Rule[]) => number[] | null = (r) => r.map(() => 0)) {
  core = new MockCore();
  fake = installConfigCore(core, withConfig(rules.length ? { "link_positions.exclude": rules } : {}));
  const preview = vi.fn((args: unknown) => ({ links: hits(rulesOf(args as CrawlConfigDto)) }));
  core.handlers.set("config.positionRulePreview", preview as never);
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
  render(<ConfigHost />);
  act(() => openConfig({ anchor: "link_positions" }));
  const dialog = await screen.findByRole("dialog", { name: "Crawl configuration" });
  await within(dialog).findByRole("button", { name: ADD });
  return { dialog, preview };
}
const ADD = "Add “do not follow” rule";
afterEach(() => { act(() => closeConfig()); cleanup(); setClient(null); });

const group = (dialog: HTMLElement, name: string) => within(dialog).getByRole("group", { name });
const field = (box: HTMLElement, name: RegExp) => within(box).getByRole("textbox", { name });
const type = (el: HTMLElement, value: string) => fireEvent.change(el, { target: { value } });
const save = async (dialog: HTMLElement) => {
  // „OK“ ist gesperrt, bis der Kern den Entwurf geprüft hat (entprellt).
  const ok = within(dialog).getByRole("button", { name: "OK" });
  await waitFor(() => expect(ok).toBeEnabled());
  fireEvent.click(ok);
  await waitFor(() => expect(fake.setCalls).toHaveLength(1));
  return rulesOf(fake.setCalls[0]!);
};

// spec: INTEG-085
// acceptance: independent
it("adds a rule with name, positions, path substrings, exception and scope", async () => {
  const { dialog } = await open([]);
  fireEvent.click(within(dialog).getByRole("button", { name: ADD }));
  const fresh = group(dialog, "Rule 1");
  // Zur Wahl stehen die Positionen der Konfiguration (INTEG-081); der Geltungsbereich beginnt mit „intern“.
  const names = within(within(fresh).getByRole("group", { name: "Positions" })).getAllByRole("checkbox").map((c) => c.closest("label")!.textContent);
  expect(names).toEqual(expect.arrayContaining(["Navigation", "Header", "Footer", "Content"]));
  const scope = within(fresh).getByRole("combobox", { name: /Applies to/ }) as HTMLSelectElement;
  expect(scope.value).toBe("internal");
  type(field(fresh, /^Name/), "Facets");
  const box = group(dialog, "Facets");
  fireEvent.click(within(box).getByRole("checkbox", { name: "Footer" }));
  fireEvent.click(within(box).getByRole("checkbox", { name: "Navigation" }));
  fireEvent.click(within(box).getByRole("checkbox", { name: "Navigation" }));
  type(field(box, /Link path substrings/), "div[@id='mega-menu']\nfacets");
  type(field(box, /Follow anyway/), ".*\\?color=[a-z]+");
  fireEvent.change(within(box).getByRole("combobox", { name: /Applies to/ }), { target: { value: "all" } });
  expect(await save(dialog)).toEqual([
    { name: "Facets", positions: ["Footer"], path_contains: ["div[@id='mega-menu']", "facets"], allow_url: ".*\\?color=[a-z]+", scope: "all" },
  ]);
});

// spec: INTEG-085
// acceptance: independent
it("removes and reorders rules without touching the others", async () => {
  const [a, b, c] = [rule("A", { scope: "all" }), rule("B", { path_contains: ["nav"] }), rule("C", { allow_url: ".*x" })];
  const { dialog } = await open([a, b, c]);
  fireEvent.click(within(group(dialog, "C")).getByRole("button", { name: /up/i }));
  fireEvent.click(within(group(dialog, "A")).getByRole("button", { name: /remove/i }));
  expect(within(dialog).queryByRole("group", { name: "A" })).toBeNull();
  expect(await save(dialog)).toEqual([c, b]);
});

// spec: INTEG-085
// acceptance: independent
it("shows the number of matching links per rule and recalculates it for the draft", async () => {
  const count = (r: Rule) => (r.positions.includes("Footer") ? 1240 : 0) + (r.allow_url ? -40 : 0);
  const { dialog, preview } = await open([rule("No footer"), rule("No header", { positions: ["Header"] })], (rules) => rules.map(count));
  const status = (name: string) => within(group(dialog, name)).getByRole("status");
  await waitFor(() => expect(status("No footer")).toHaveTextContent(/1[,.]240/));
  expect(status("No header")).toHaveTextContent(/\b0\b/);
  type(field(group(dialog, "No footer"), /Follow anyway/), ".*/imprint");
  await waitFor(() => expect(status("No footer")).toHaveTextContent(/1[,.]200/));
  expect(rulesOf(preview.mock.lastCall![0] as CrawlConfigDto)[0]!.allow_url).toBe(".*/imprint");
  // Die Vorschau übernimmt nichts.
  expect(fake.setCalls).toHaveLength(0);
});

// spec: INTEG-085
// acceptance: independent
it("says why there is no number when link paths are not stored", async () => {
  const { dialog } = await open([rule("No footer")], () => null);
  const status = await within(group(dialog, "No footer")).findByRole("status");
  expect(status).toHaveTextContent(/link paths/);
  expect(status.textContent).not.toMatch(/\d/);
});

// spec: INTEG-085
// acceptance: independent
// Klarstellung: „Die Oberfläche weist darauf hin“ (Pause: Änderungen wirken nur auf danach geparste Seiten).
it("explains that already crawled or queued URLs are not affected by a change", async () => {
  const { dialog } = await open([]);
  expect(dialog).toHaveTextContent(/already crawled or queued/);
});

// spec: INTEG-085
// spec: CRAWL-109
// acceptance: independent
it("shows an error of the core at the rule it belongs to", async () => {
  const { dialog } = await open([rule("Good"), rule("Broken")]);
  core.handlers.set("config.validate", ((args: unknown) => rulesOf(args as CrawlConfigDto).flatMap((r, i) => r.allow_url === "(" ? [{
    path: `link_positions.exclude[${i}].allow_url`, messageKey: "err-config-validation", args: { code: "InvalidValue", reason: "REASON-OF-THE-CORE" }, line: null, column: null, warning: false,
  }] : [])) as never);
  type(field(group(dialog, "Broken"), /Follow anyway/), "(");
  await within(group(dialog, "Broken")).findByText(/REASON-OF-THE-CORE/);
  expect(within(group(dialog, "Good")).queryByText(/REASON-OF-THE-CORE/)).toBeNull();
  expect(field(group(dialog, "Broken"), /Follow anyway/)).toBeInvalid();
});

// spec: INTEG-085
// acceptance: independent
it("stores no rule section when the last rule is removed", async () => {
  const { dialog, preview } = await open([rule("Only")]);
  fireEvent.click(within(group(dialog, "Only")).getByRole("button", { name: /remove/i }));
  expect(await save(dialog)).toEqual([]);
  expect(preview.mock.calls.every(([args]) => rulesOf(args as CrawlConfigDto).length > 0)).toBe(true);
});
