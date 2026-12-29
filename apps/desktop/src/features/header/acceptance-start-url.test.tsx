// acceptance: independent
// Unabhängige Abnahme CRAWL-001, Klarstellung vom 29.12.2026: Zugangsdaten in der Start-URL gelangen weder in den Crawl-Start
// noch in das Feld, die Autovervollständigung oder den gespeicherten UI-Zustand. Der nachgebildete Kern antwortet wie
// `crawl.validateStartUrl` laut Spec: mit der Adresse ohne Zugangsdaten.
import { afterEach, beforeEach, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Header } from "./Header";
import { setupHeader } from "./fixtures/setup";
import { useSession } from "../../state/session";
import { setClient } from "../../ipc/client";
import { setLanguage } from "../../i18n";

const SECRET = "start-geheim-001";
let core: ReturnType<typeof setupHeader>;

beforeEach(async () => {
  core = setupHeader();
  core.handlers.set("crawl.validateStartUrl", (args) => {
    const url = new URL((args as { input: string }).input);
    url.username = "";
    url.password = "";
    return { normalized: url.href };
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
