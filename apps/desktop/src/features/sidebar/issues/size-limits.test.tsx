// Paket filter-anzeige: Größengrenzen stehen in der Konfiguration in Bytes, ihre Filter heißen nach MB. Befundliste, Kopie, Suche und
// „Top-Probleme“ zeigen den Namen, den der Kern im Katalog aufgelöst hat.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Providers } from "../../../app/Providers";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { TabInfo } from "../../../ipc/gen/TabInfo";
import tick from "../../../ipc/__fixtures__/Tick.json";
import sidebar from "../../../../e2e/sidebar/sidebar-dto.json";
import { useSession } from "../../../state/session";
import { flushUiState } from "../../../state/uistate";
import { useTabs } from "../../../state/tabs";
import { fixtureTabs } from "../../table/fixtures/core";
import { Dashboard } from "../../dashboard/Dashboard";
import { Issues } from "./Issues";

const MB = 1_048_576;
/** Every template with a byte limit (`names::label_with` in the core), with the catalog's name for a limit in MB. */
const LIMITS = [
  { tab: "Validation", path: "validation.html_doc_max_bytes", template: "HTML Document Over {validation.html_doc_max_bytes}MB", mb: 2, id: (n: number) => `HTML Document Over ${n}MB`, de: "Validierung: HTML-Dokument über 2MB" },
  { tab: "Validation", path: "validation.resource_max_bytes", template: "Resource Over {validation.resource_max_bytes}MB", mb: 2, id: (n: number) => `Resource Over ${n}MB`, de: "Validierung: Ressource über 2MB" },
  { tab: "Social", path: "social.image_max_bytes", template: "Social Image Over {social.image_max_bytes} MB", mb: 8, id: (n: number) => `Social Image Over ${n} MB`, de: "Social: Vorschaubild über 8 MB" },
];
const catalog = (scale = 1): TabInfo[] => ["Validation", "Social"].map(tab => ({ ...fixtureTabs[0]!, id: tab, filters: LIMITS.filter(l => l.tab === tab)
  .map(l => ({ ...fixtureTabs[0]!.filters[0]!, id: l.id(l.mb * scale), labelTemplate: l.template, params: { [l.path]: l.mb * scale * MB } })) }));
const configOf = (scale = 1) => ({ schemaVersion: 2, generator: "fixture", config: { validation: { html_doc_max_bytes: 2 * scale * MB, resource_max_bytes: 2 * scale * MB }, social: { image_max_bytes: 8 * scale * MB } } });

let core: MockCore;
beforeEach(async () => {
  core = new MockCore();
  core.handlers.set("sidebar.issues", () => LIMITS.map(l => ({ ...sidebar.issues[0], id: `${l.tab}/${l.template}`, tab: l.tab, filter: l.template, count: 1, segmentShares: [] })));
  core.handlers.set("sidebar.overview", () => sidebar.overview);
  core.handlers.set("config.get", () => configOf());
  core.handlers.set("catalog.tabs", () => catalog());
  setClient(createClient(core.transport()));
  useSession.setState({ crawl: tick.crawl as CrawlStatus });
  useTabs.setState({ catalog: catalog(), order: ["Validation", "Social"], hidden: [], active: "Validation", queries: {}, loaded: true, view: "tabs", groupActive: {}, error: null });
  await setLanguage("de");
});
afterEach(async () => { await flushUiState(); cleanup(); setClient(null); await setLanguage("en"); });
const configLoaded = () => waitFor(() => expect(core.calls.some(c => c.cmd === "config.get")).toBe(true));

// spec: UI-062
// spec: UI-064
// spec: TECH-289 [P1]
// spec: TECH-290 [P1]
it("the issues list, its copy and its search name size limits in MB, never in bytes", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  render(<Providers><Issues needsAnalysis={false} /></Providers>);
  await configLoaded();
  for (const l of LIMITS) expect(await screen.findByRole("button", { name: l.de })).toBeVisible();
  expect(document.body.textContent).not.toMatch(/\d{7}|\{/);
  fireEvent.click(screen.getByRole("button", { name: "Kopieren" }));
  for (const l of LIMITS) await waitFor(() => expect(writeText).toHaveBeenLastCalledWith(expect.stringContaining(`${l.tab}: ${l.id(l.mb)}\t`)));
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "über 2MB" } });
  expect(screen.getByRole("button", { name: LIMITS[0]!.de })).toBeVisible();
  expect(screen.queryByRole("button", { name: LIMITS[2]!.de })).toBeNull();
});

// spec: UI-004 [P1]
// spec: UI-064
it("„Top-Probleme“ names size limits in MB", async () => {
  render(<Providers><Dashboard /></Providers>);
  await configLoaded();
  for (const l of LIMITS) expect(await screen.findByRole("button", { name: new RegExp(`^${l.de}`) })).toBeVisible();
});

// spec: UI-064
it("a limit changed after the catalog was loaded fetches the new names once", async () => {
  core.handlers.set("config.get", () => configOf(2));
  core.handlers.set("catalog.tabs", () => catalog(2));
  render(<Providers><Issues needsAnalysis={false} /></Providers>);
  expect(await screen.findByRole("button", { name: "Validierung: HTML-Dokument über 4MB" })).toBeVisible();
  expect(core.calls.filter(c => c.cmd === "catalog.tabs")).toHaveLength(1);
});
