// Konfiguration › Spider › Crawl › „Diese Sitemaps crawlen“ (CRAWL-059) mit Vorschau der relativen Angaben (CRAWL-148).
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { MockCore } from "../../../../ipc/transport/mock";
import { useSession } from "../../../../state/session";
import { useHeader } from "../../../header/model";
import { ConfigHost } from "../../frame/ConfigHost";
import { closeConfig, openConfig } from "../../frame/store";
import { installConfigCore, type FakeConfigCore } from "../../frame/testing";
import { resolveSitemaps } from "./SitemapPreview";

let fake: FakeConfigCore;

beforeEach(async () => {
  const core = new MockCore();
  fake = installConfigCore(core);
  setClient(createClient(core.transport("main")));
  await setLanguage("de");
  useSession.setState({ crawl: null });
  useHeader.setState({ mode: "spider", url: "" });
  render(<ConfigHost />);
});
afterEach(() => {
  act(() => closeConfig());
  cleanup();
  useHeader.setState({ mode: "spider", url: "" });
});

// spec: CRAWL-148
it("zeigt je relativer Zeile die aufgelöste Adresse, sobald eine Start-URL eingegeben ist, und speichert die Eingabe unverändert", async () => {
  act(() => openConfig({ anchor: "sitemaps.urls" }));
  const dialog = await screen.findByRole("dialog", { name: "Crawl-Konfiguration" });
  const field = await within(dialog).findByRole("textbox", { name: "Diese Sitemaps crawlen" });
  fireEvent.change(field, { target: { value: "/sitemap.xml\nextra.xml\nhttps://cdn.test/s.xml" } });
  expect(within(dialog).queryByTestId("sitemap-preview")).toBeNull();
  act(() => useHeader.setState({ url: "site.test/shop/" }));
  const rows = () => within(within(dialog).getByTestId("sitemap-preview")).getAllByRole("listitem").map((r) => r.textContent);
  expect(rows()).toEqual(["/sitemap.xml → https://site.test/sitemap.xml", "extra.xml → https://site.test/shop/extra.xml"]);
  // Listenmodus: keine Start-URL, keine Vorschau
  act(() => useHeader.setState({ mode: "list" }));
  expect(within(dialog).queryByTestId("sitemap-preview")).toBeNull();
  fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
  await waitFor(() => expect(fake.setCalls).toHaveLength(1));
  expect((fake.config.sitemaps as { urls: string[] }).urls).toEqual(["/sitemap.xml", "extra.xml", "https://cdn.test/s.xml"]);
});

// spec: CRAWL-148
it("lässt absolute, fremde und unlesbare Zeilen aus der Vorschau", () => {
  expect(resolveSitemaps(["https://a.test/s.xml", "ftp://a.test/s.xml", "http://[kaputt", " ", " s.xml "], "https://site.test/")).toEqual([{ entry: "s.xml", url: "https://site.test/s.xml" }]);
  expect(resolveSitemaps(["/s.xml"], null)).toEqual([]);
});
