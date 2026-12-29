// acceptance: independent
// Unabhängige Abnahme CRAWL-148: Vorschau der aufgelösten Adresse unter „Diese Sitemaps crawlen“ im Konfigurationsdialog.
// Erwartungen allein aus docs/spec/01-crawl.md (CRAWL-148): je relativer Zeile die gegen die eingegebene Start-URL aufgelöste
// Adresse (WHATWG), nichts ohne Start-URL; absolute und verworfene Zeilen haben keine Vorschau; gespeichert wird die Eingabe.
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

const LABEL = ["Crawl-Konfiguration", "Diese Sitemaps crawlen"] as const;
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

async function openField() {
  act(() => openConfig({ anchor: "sitemaps.urls" }));
  const dialog = await screen.findByRole("dialog", { name: LABEL[0] });
  const field = await within(dialog).findByRole<HTMLTextAreaElement>("textbox", { name: LABEL[1] });
  const type = (lines: string[]) => fireEvent.change(field, { target: { value: lines.join("\n") } });
  /** Der Text des Dialogs ohne das Eingabefeld selbst. */
  const shown = () => [...dialog.querySelectorAll("li, p, dd, td, output")].map((e) => e.textContent ?? "").join("\n");
  return { dialog, field, type, shown };
}
const start = (url: string, mode: "spider" | "list" = "spider") => act(() => useHeader.setState({ url, mode }));

// spec: CRAWL-148
it("löst gegen die eingegebene Start-URL auf und folgt ihr", async () => {
  const { type, shown } = await openField();
  type(["/sitemap.xml", "extra.xml", "../oben.xml", "//cdn.test/karte.xml"]);
  expect(shown()).not.toContain("/karte.xml");
  start("https://site.test/shop/");
  for (const url of ["https://site.test/sitemap.xml", "https://site.test/shop/extra.xml", "https://site.test/oben.xml", "https://cdn.test/karte.xml"]) expect(shown()).toContain(url);
  // Ohne Schrägstrich am Ende ist `shop` kein Ordner; ein Dateiname, Query und Fragment zählen nicht mit.
  start("https://site.test/shop");
  expect(shown()).toContain("https://site.test/extra.xml");
  start("http://andere.test/a/seite.html?x=/y/#z");
  expect(shown()).toContain("http://andere.test/a/extra.xml");
  expect(shown()).toContain("http://cdn.test/karte.xml");
  expect(shown()).not.toContain("site.test");
});

// spec: CRAWL-148
it("zeigt im Listenmodus und für absolute oder verworfene Zeilen keine Adresse", async () => {
  const { type, shown } = await openField();
  start("https://site.test/");
  type(["https://cdn.test/s.xml", "ftp://site.test/ftp.xml", "http://[kaputt/k.xml", "   "]);
  for (const part of ["cdn.test/s.xml", "ftp.xml", "k.xml"]) expect(shown()).not.toContain(part);
  type(["/sitemap.xml"]);
  expect(shown()).toContain("https://site.test/sitemap.xml");
  start("https://site.test/", "list");
  expect(shown()).not.toContain("https://site.test/sitemap.xml");
});

// spec: CRAWL-148
// spec: OUT-225
it("zeigt keine Zugangsdaten aus der Start-URL", async () => {
  const { type, shown } = await openField();
  start("https://nutzer:geheim-148-ui@site.test/shop/");
  type(["/sitemap.xml"]);
  expect(shown()).not.toContain("geheim-148-ui");
});

// spec: CRAWL-148
// spec: OUT-221
it("speichert die Zeile wie eingegeben, auch mit Start-URL", async () => {
  const { dialog, type } = await openField();
  start("https://site.test/shop/");
  type(["/sitemap.xml", "extra.xml"]);
  fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
  await waitFor(() => expect(fake.setCalls).toHaveLength(1));
  expect((fake.setCalls[0]!.config as { sitemaps: { urls: string[] } }).sitemaps.urls).toEqual(["/sitemap.xml", "extra.xml"]);
});
