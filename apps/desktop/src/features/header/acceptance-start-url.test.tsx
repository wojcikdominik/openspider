// acceptance: independent
// Unabhängige Abnahme CRAWL-001, Klarstellung vom 29.12.2026: Zugangsdaten in der Start-URL gelangen weder in den Crawl-Start
// noch in das Feld, die Autovervollständigung oder den gespeicherten UI-Zustand. Der nachgebildete Kern antwortet wie
// `crawl.validateStartUrl` laut Spec: mit der Adresse ohne Zugangsdaten und der Angabe, ob welche entfernt wurden.
import { afterEach, beforeEach, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Header } from "./Header";
import { setupHeader } from "./fixtures/setup";
import { Notifications } from "../notifications/Notifications";
import { useHeader } from "./model";
import { useSession } from "../../state/session";
import { setClient } from "../../ipc/client";
import { setLanguage } from "../../i18n";

const SECRET = "start-geheim-001";
let core: ReturnType<typeof setupHeader>;

beforeEach(async () => {
  core = setupHeader();
  core.handlers.set("crawl.validateStartUrl", (args) => {
    const url = new URL((args as { input: string }).input);
    const credentialsRemoved = url.username !== "" || url.password !== "";
    url.username = "";
    url.password = "";
    return { normalized: url.href, credentialsRemoved };
  });
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); });

const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);
const field = () => screen.getByLabelText<HTMLInputElement>("Start URL");
const suggestions = () => [...document.querySelectorAll("datalist option")].map((o) => o.getAttribute("value"));
const settle = () => act(async () => { await new Promise((r) => setTimeout(r, 30)); });

async function startWith(value: string) {
  render(<Header />);
  fireEvent.change(field(), { target: { value } });
  const start = screen.getByRole("button", { name: "Start" });
  expect(start, "die Eingabe wird angenommen").toBeEnabled();
  fireEvent.click(start);
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  await waitFor(() => expect(calls("uistate.save")).toHaveLength(1));
  await settle();
}

// spec: CRAWL-001
// spec: OUT-225
it.each([
  [`https://nutzer:${SECRET}@site.test/a`, "https://site.test/a"],
  [`https://${SECRET}@site.test/a`, "https://site.test/a"],
  [`https://:${SECRET}@site.test/a`, "https://site.test/a"],
  [`https://n%40me:${SECRET}%2F@site.test/a`, "https://site.test/a"],
  [`https://nutzer:${SECRET}@site.test/@profil/a@b`, "https://site.test/@profil/a@b"],
])("startet %s ohne Zugangsdaten und merkt sich nur die bereinigte Adresse", async (input, clean) => {
  await startWith(input);
  expect(calls("crawl.start")[0]?.args).toMatchObject({ source: { kind: "spider", url: clean } });
  expect(field().value).toBe(clean);
  expect(suggestions()).toEqual([clean]);
  expect(core.uiState.state).toMatchObject({ header: { history: [clean] } });
  expect(JSON.stringify(core.uiState.state)).not.toContain(SECRET);
  expect(document.body.innerHTML).not.toContain(SECRET);
  expect(JSON.stringify(useSession.getState().notices)).not.toContain(SECRET);
});

/** Sichtbare Hinweise: innerste Elemente, deren Text sagt, dass Zugangsdaten entfernt wurden. */
const hints = (pattern: RegExp) =>
  [...document.body.querySelectorAll<HTMLElement>("*")].filter((e) => pattern.test(e.textContent ?? "") && ![...e.children].some((c) => pattern.test(c.textContent ?? "")));

// Der Weg vom Kern zur Anzeige steht nicht in der Spec; verlangt ist, dass der Nutzer den Hinweis einmal sieht.
// spec: CRAWL-001
it.each([
  ["de", "Start-URL", /Zugangsdaten[^]*entfernt/i, /Authentifizierung/i],
  ["en", "Start URL", /(credentials|login|user ?name)[^]*removed|removed[^]*(credentials|login|user ?name)/i, /Authentication/i],
] as const)("zeigt den Hinweis genau einmal und danach die bereinigte Adresse (%s)", async (lang, label, removed, where) => {
  await setLanguage(lang);
  render(<><Notifications /><Header /></>);
  const input = screen.getByLabelText<HTMLInputElement>(label);
  fireEvent.change(input, { target: { value: `https://nutzer:${SECRET}@site.test/a` } });
  fireEvent.submit(input.closest("form")!);
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  await waitFor(() => expect(hints(removed)).toHaveLength(1));
  expect(hints(removed)[0]).toBeVisible();
  expect(document.body.textContent).toMatch(where);
  expect(input.value).toBe("https://site.test/a");
  expect(document.body.innerHTML).not.toContain(SECRET);
});

// spec: CRAWL-001
it("zeigt ohne Zugangsdaten keinen Hinweis", async () => {
  await setLanguage("de");
  render(<><Notifications /><Header /></>);
  const input = screen.getByLabelText<HTMLInputElement>("Start-URL");
  fireEvent.change(input, { target: { value: "https://site.test/@profil/a@b" } });
  fireEvent.submit(input.closest("form")!);
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  await settle();
  expect(hints(/Zugangsdaten/i)).toHaveLength(0);
});

// spec: CRAWL-001
it("bereinigt auch die Sitemap als Listenquelle", async () => {
  useHeader.setState({ mode: "list" });
  render(<Header />);
  fireEvent.change(screen.getByLabelText("Source"), { target: { value: "sitemap" } });
  fireEvent.change(screen.getByLabelText("Sitemap URL"), { target: { value: `https://nutzer:${SECRET}@site.test/karte.xml` } });
  fireEvent.click(screen.getByRole("button", { name: "Start" }));
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  expect(calls("crawl.start")[0]?.args).toMatchObject({ source: { kind: "list", items: ["https://site.test/karte.xml"] } });
});

// spec: CRAWL-001
it("lässt ein @ im Pfad unverändert", async () => {
  await startWith("https://site.test/@profil/a@b");
  expect(calls("crawl.start")[0]?.args).toMatchObject({ source: { kind: "spider", url: "https://site.test/@profil/a@b" } });
});

// spec: CRAWL-001
// spec: OUT-225
it("wiederholt das Kennwort nicht, wenn der Kern die Adresse ablehnt", async () => {
  core.handlers.set("crawl.validateStartUrl", () => { throw new Error("err-url"); });
  render(<Header />);
  fireEvent.change(field(), { target: { value: `https://nutzer:${SECRET}@site.test/a` } });
  fireEvent.click(screen.getByRole("button", { name: "Start" }));
  await waitFor(() => expect(calls("crawl.validateStartUrl")).toHaveLength(1));
  await settle();
  expect(calls("crawl.start")).toHaveLength(0);
  expect(JSON.stringify(useSession.getState().notices)).not.toContain(SECRET);
  expect(JSON.stringify(core.uiState.state)).not.toContain(SECRET);
});
