import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { EvnxtHaltReason } from "../../ipc/gen/EvnxtHaltReason";
import { MockCore } from "../../ipc/transport/mock";
import tickFixture from "../../ipc/__fixtures__/Tick.json";
import { useSession } from "../../state/session";
import { runAction } from "../../ui/actions";
import { allMenuContributions } from "../../ui/menu/registry";
import { CrawlsHost } from "../crawls/CrawlsHost";
import { fixtureRows, managementFixture } from "../crawls/fixtures/core";
import { useCrawlsDialog } from "../crawls/model";
import { Header } from "../header/Header";
import { useHeader } from "../header/model";
import { ApiAccessDialog } from "../integrations/ApiAccessDialog";
import { openApiAccess, useIntegrations } from "../integrations/store";
import { EvnxtHost, EvnxtStatusItem, openSend, useEvnxt } from "./index";
import { openProgress, resetEvnxt } from "./store";
import { CONNECTED, CRAWL, DISCONNECTED, evnxtError, installEvnxt, PREVIEW, send, SITES, upload, type EvnxtFixture } from "./fixtures/core";

const KEY = "evx_TEST_never_shown_4711";
let core: MockCore;
let fx: EvnxtFixture;
const crawlStatus = (over: Partial<CrawlStatus>): CrawlStatus => ({ ...(tickFixture.crawl as CrawlStatus), crawlId: CRAWL, mode: "spider", phase: "completed", ...over });
const dialog = (name?: string | RegExp) => screen.findByRole("dialog", name ? { name } : {});
const press = (name: string | RegExp, root: HTMLElement = document.body) => fireEvent.click(within(root).getByRole("button", { name }));

function setup(over: Partial<EvnxtFixture> = {}) {
  fx = installEvnxt(core, over);
  return fx;
}
async function host(over: Partial<EvnxtFixture> = {}) {
  setup(over);
  render(<><EvnxtHost /><EvnxtStatusItem /></>);
  await waitFor(() => expect(useEvnxt.getState().status).toEqual(fx.status));
  if (fx.status.account) await waitFor(() => expect(fx.calls("evnxt.sends")).toHaveLength(1));
}

beforeEach(async () => {
  resetEvnxt();
  core = new MockCore();
  core.handlers.set("api.list", () => []);
  core.handlers.set("api.status", () => []);
  core.handlers.set("api.getSettings", () => ({ kind: "ga4", values: {} }));
  core.handlers.set("crawls.list", () => []);
  setClient(createClient(core.transport("main")));
  useSession.setState({ crawl: null, ops: {}, notices: [] });
  useIntegrations.setState({ dialog: null });
  useCrawlsDialog.setState({ open: false });
  useHeader.setState({ mode: "spider", url: "https://example.org/", scope: "domain" });
  await setLanguage("en");
});
afterEach(async () => { cleanup(); setClient(null); localStorage.clear(); await setLanguage("en"); });

describe("Ohne verbundenes Konto (CLOUD-002)", () => {
  // spec: CLOUD-002
  it("kein Menüpunkt, keine Statusanzeige, keine Auswahl; gelesen wird nur der Status", async () => {
    await host({ status: DISCONNECTED, sends: [send()], uploads: [upload()] });
    render(<Header />);
    act(() => openSend(CRAWL));
    expect(allMenuContributions().flatMap((c) => c.items).some((i) => i.id === "evnxt.send")).toBe(false);
    expect(screen.queryByTestId("evnxt-status")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByText("Cloud Crawl")).toBeNull();
    expect(new Set(core.calls.map((c) => c.cmd).filter((c) => c.startsWith("evnxt.")))).toEqual(new Set(["evnxt.status"]));
  });

  // spec: CLOUD-002
  it("nach dem Verbinden erscheinen die Einstiege ohne Neustart, nach dem Trennen verschwinden sie", async () => {
    await host({ status: DISCONNECTED });
    render(<Header />);
    fx.status = CONNECTED;
    act(() => fx.tick());
    expect(await screen.findByRole("checkbox", { name: "Cloud Crawl" })).not.toBeChecked();
    expect(allMenuContributions().flatMap((c) => c.items).some((i) => i.id === "evnxt.send")).toBe(true);
    fx.status = DISCONNECTED;
    act(() => fx.tick());
    await waitFor(() => expect(screen.queryByRole("checkbox", { name: "Cloud Crawl" })).toBeNull());
    expect(allMenuContributions().flatMap((c) => c.items).some((i) => i.id === "evnxt.send")).toBe(false);
  });

  // spec: CLOUD-002
  it("ein Fehler beim Lesen bleibt ohne Meldung", async () => {
    setup();
    fx.fail["evnxt.status"] = evnxtError("storage_error");
    render(<EvnxtHost />);
    await waitFor(() => expect(fx.calls("evnxt.status")).toHaveLength(1));
    expect(document.body.textContent).toBe("");
    expect(useSession.getState().notices).toEqual([]);
  });
});

describe("Eintrag „evnxt“ unter „API-Zugriff“ (CLOUD-001, CLOUD-003, CLOUD-017)", () => {
  async function open(over: Partial<EvnxtFixture> = {}) {
    setup(over);
    render(<ApiAccessDialog />);
    act(() => openApiAccess("evnxt"));
    return dialog("API access");
  }

  // spec: CLOUD-001
  // spec: INTEG-001
  it("Verbinden: genau eine Anfrage, Status, Rechte, Websites; der Schlüssel bleibt nirgends stehen", async () => {
    const box = await open({ status: DISCONNECTED });
    const status = within(box).getByTestId("integ-status-evnxt");
    await waitFor(() => expect(status).toHaveTextContent("Not connected"));
    expect(within(box).getByText(/appear in evnxt under the workspace, not under your name/)).toBeVisible();
    const button = within(box).getByRole("button", { name: "Connect" });
    expect(button).toBeDisabled();
    let release: () => void = () => undefined;
    const answer = core.handlers.get("evnxt.connect")!;
    core.handlers.set("evnxt.connect", async (args, ctx) => { await new Promise<void>((r) => { release = r; }); return answer(args, ctx); });
    const input = within(box).getByLabelText("API key from evnxt") as HTMLInputElement;
    expect(input.type).toBe("password");
    fireEvent.change(input, { target: { value: ` ${KEY} ` } });
    fireEvent.click(button);
    await waitFor(() => expect(status).toHaveTextContent("Connecting…"));
    expect(input.value).toBe("");
    expect(JSON.stringify(useEvnxt.getState())).not.toContain(KEY);
    await act(async () => release());
    await waitFor(() => expect(status).toHaveTextContent("Connected (Muster GmbH)"));
    expect(fx.calls("evnxt.connect")).toEqual([{ key: KEY, remember: true }]);
    expect(fx.calls("evnxt.refresh")).toHaveLength(0);
    expect(within(box).getByText(/Read crawls, Send crawls/)).toBeVisible();
    const sites = within(box).getByTestId("evnxt-websites");
    expect(sites).toHaveTextContent("Website example.org (example.org)");
    expect(sites).toHaveTextContent("Quota: 3 of 100 used (uploads per month).");
    expect(within(box).queryByLabelText("API key from evnxt")).toBeNull();
    expect(document.body.innerHTML + JSON.stringify(localStorage)).not.toContain(KEY);
  });

  // spec: CLOUD-001
  it("401 und Zeitüberschreitung stehen im Status; danach lässt sich sofort ein neuer Schlüssel eingeben", async () => {
    const box = await open({ status: DISCONNECTED });
    const failWith = async (error: ReturnType<typeof evnxtError>) => {
      fx.fail["evnxt.connect"] = error;
      fx.status = { ...DISCONNECTED, state: "error", error };
      fireEvent.change(within(box).getByLabelText("API key from evnxt"), { target: { value: KEY } });
      press("Connect", box);
    };
    await failWith(evnxtError("unauthenticated", { status: 401, message: `bad key ${KEY}` }));
    const status = within(box).getByTestId("integ-status-evnxt");
    await waitFor(() => expect(status).toHaveTextContent("Error: 401 The key is not valid."));
    expect(document.body.textContent).not.toContain(KEY);
    await failWith(evnxtError("timeout", { seconds: 30 }));
    await waitFor(() => expect(status).toHaveTextContent("Error: Timed out after 30 s"));
    press("Disconnect", box);
    await waitFor(() => expect(status).toHaveTextContent("Not connected"));
  });

  // spec: CLOUD-001
  it("Schlüssel ohne Senderecht: Grund; nur für die Sitzung: Hinweis", async () => {
    const box = await open({ status: { ...CONNECTED, sessionOnly: true, account: { ...CONNECTED.account!, scopes: ["crawl:read"], canSend: false } } });
    expect(await within(box).findByText(/The key does not allow sending/)).toBeVisible();
    expect(within(box).getByText(/only kept until you quit OpenSpider/)).toBeVisible();
  });

  // spec: CLOUD-003
  it("ohne geladene Websites holt das Öffnen sie einmal; eine gesperrte Website nennt den Grund", async () => {
    const box = await open({ status: { ...CONNECTED, websites: null } });
    await waitFor(() => expect(fx.calls("evnxt.refresh")).toHaveLength(1));
    expect(await within(box).findByTestId("evnxt-websites")).toBeVisible();
    fx.status = { ...CONNECTED, websites: [{ ...SITES[0]!, uploadsAllowed: false, quota: null }] };
    press("Refresh", box);
    expect(await within(box).findByText("Not enabled for this website in evnxt")).toBeVisible();
    expect(within(box).getByText("Quota: not specified")).toBeVisible();
  });

  // spec: CLOUD-012
  it("neuer Schlüssel für dasselbe Konto, ohne vorher zu trennen", async () => {
    const box = await open();
    await waitFor(() => expect(within(box).getByRole("button", { name: "Use a different key…" })).toBeEnabled());
    press("Use a different key…", box);
    fireEvent.change(within(box).getByLabelText("API key from evnxt"), { target: { value: KEY } });
    fireEvent.submit(within(box).getByLabelText("API key from evnxt").closest("form")!);
    await waitFor(() => expect(fx.calls("evnxt.connect")).toHaveLength(1));
    expect(fx.calls("evnxt.disconnect")).toHaveLength(0);
  });

  // spec: CLOUD-001
  it("Trennen fragt nach, solange gesendet wird", async () => {
    const box = await open();
    act(() => useEvnxt.setState({ sends: [send()] }));
    await waitFor(() => expect(within(box).getByRole("button", { name: "Disconnect" })).toBeEnabled());
    press("Disconnect", box);
    const ask = await dialog("Disconnect the evnxt account?");
    expect(fx.calls("evnxt.disconnect")).toHaveLength(0);
    press("Disconnect", ask);
    await waitFor(() => expect(fx.calls("evnxt.disconnect")).toHaveLength(1));
    await waitFor(() => expect(within(box).getByTestId("integ-status-evnxt")).toHaveTextContent("Not connected"));
  });

  // spec: CLOUD-017
  it("Einwilligung ansehen und zurücknehmen", async () => {
    const box = await open();
    expect(await within(box).findByTestId("evnxt-consent")).toHaveTextContent("You have agreed");
    press("What is sent?", box);
    const flow = await dialog("What is sent?");
    expect(within(flow).getByTestId("evnxt-kinds").children).toHaveLength(fx.consent.dataKinds.length);
    press("Close", flow);
    press("Withdraw consent", box);
    await waitFor(() => expect(within(box).getByTestId("evnxt-consent")).toHaveTextContent("You have not agreed yet"));
    expect(fx.calls("evnxt.consentWithdraw")).toHaveLength(1);
  });
});

// spec: CLOUD-015
// spec: CLOUD-017
it("Zurücknehmen nennt vorher die Aufgaben mit eigener Einwilligung; Abbrechen ändert nichts", async () => {
  setup();
  render(<ApiAccessDialog />);
  act(() => openApiAccess("evnxt"));
  const box = await dialog("API access");
  const button = await within(box).findByRole("button", { name: "Withdraw consent" });
  await waitFor(() => expect(button).toBeEnabled());
  // Erst nach dem Öffnen gespeichert, ohne Tick: Die App liest vor dem Zurücknehmen neu.
  fx.consent = { ...fx.consent, ownConsentTasks: ["Nightly", "Weekly shop"] };
  fireEvent.click(button);
  const ask = await dialog("Withdraw consent");
  expect(within(ask).getAllByRole("listitem").map((x) => x.textContent)).toEqual(["Nightly", "Weekly shop"]);
  expect(ask).toHaveTextContent("have their own consent and will keep sending");
  press("Cancel", ask);
  expect(fx.calls("evnxt.consentWithdraw")).toHaveLength(0);
  await waitFor(() => expect(button).toBeEnabled());
  press("Withdraw consent", box);
  press("Withdraw consent", await dialog("Withdraw consent"));
  await waitFor(() => expect(fx.calls("evnxt.consentWithdraw")).toHaveLength(1));
  await waitFor(() => expect(within(box).getByTestId("evnxt-consent")).toHaveTextContent("You have not agreed yet"));
});

describe("Sendedialog (CLOUD-010, CLOUD-017)", () => {
  const openForm = async (over: Partial<EvnxtFixture> = {}) => {
    await host(over);
    act(() => openSend(CRAWL));
    const box = await dialog();
    await waitFor(() => expect(fx.calls("evnxt.prepare").length).toBeGreaterThan(0));
    return box;
  };

  // spec: CLOUD-010
  it("nennt Empfänger, Crawl, Größe, Kontingent und was nicht mitgeht; Senden geht erst auf Klick und läuft dann im Hintergrund", async () => {
    const box = await openForm();
    expect(await within(box).findByTestId("evnxt-recipient")).toHaveTextContent("Recipient: evnxt, account Muster GmbH");
    for (const text of ["Alpha", "https://example.org/", "1,234", "approx. 12.3 MB"]) expect(box).toHaveTextContent(text);
    expect(box).toHaveTextContent(/Cookies, credentials, screenshots, content of other websites, AI data .* are not/);
    expect(box).toHaveTextContent("This upload counts towards the quota.");
    expect(box).toHaveTextContent("keeps the last two files per website");
    expect(within(box).getByRole("radio", { name: /Website example\.org/ })).toBeChecked();
    expect(within(box).getByTestId("evnxt-ready")).toHaveTextContent("Everything is ready.");
    expect(fx.calls("evnxt.send")).toHaveLength(0);
    fireEvent.click(within(box).getByRole("radio", { name: /shop\.example\.org/ }));
    press("Send", box);
    const progress = await dialog("Sending to evnxt");
    expect(fx.calls("evnxt.send")).toEqual([{ crawlId: CRAWL, accountId: "7", websiteId: "36", confirmed: [] }]);
    press("Continue in the background", progress);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByTestId("evnxt-status")).toHaveTextContent("evnxt: Check");
  });

  // spec: CLOUD-010
  it.each([["en", "Number of URLs", "10 crawled, 30 found"], ["de", "Anzahl URLs", "10 gecrawlt, 30 gefunden"]])("mehr gefundene als gecrawlte URLs: beide Zahlen (%s)", async (lang, label, text) => {
    await setLanguage(lang);
    const box = await openForm({ preview: { ...PREVIEW, urls: 30, urlsCrawled: 10 } });
    expect((await within(box).findByText(label)).nextElementSibling).toHaveTextContent(new RegExp(`^${text}$`));
  });

  // spec: CLOUD-010
  it("gleiche Zahlen stehen nur einmal da", async () => {
    const box = await openForm();
    expect((await within(box).findByText("Number of URLs")).nextElementSibling).toHaveTextContent(/^1,234$/);
  });

  // spec: CLOUD-017
  it("ohne Zustimmung erst die Übersicht mit jeder Datenart; Abbrechen sendet nichts, Zustimmen führt zum Formular", async () => {
    const over = { consent: { ...installEvnxt(new MockCore()).consent, granted: false }, preview: { ...PREVIEW, consentGranted: false } };
    const box = await openForm(over);
    await waitFor(() => expect(box).toHaveAccessibleName("Send crawl data to evnxt"));
    const kinds = [...within(box).getByTestId("evnxt-kinds").querySelectorAll("[data-kind]")].map((k) => k.getAttribute("data-kind"));
    expect(kinds).toEqual(fx.consent.dataKinds);
    for (const text of ["The recipient is evnxt", "Anthropic and OpenAI", "Source code of the pages", "personal data", "quota", "last two files", "delete an upload in evnxt"]) expect(box).toHaveTextContent(text);
    press("Cancel", box);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(fx.calls("evnxt.consentGrant")).toHaveLength(0);
    act(() => openSend(CRAWL));
    const again = await dialog("Send crawl data to evnxt");
    press("Agree and continue", again);
    await waitFor(() => expect(again).toHaveAccessibleName("Send to the cloud"));
    expect(fx.calls("evnxt.consentGrant")).toEqual([{ accountId: "7", contentVersion: 2 }]);
    expect(fx.calls("evnxt.send")).toHaveLength(0);
    expect(within(again).getByRole("button", { name: "Send" })).toBeEnabled();
  });

  // spec: CLOUD-017
  it("eine unbekannte Datenart steht mit ihrer Kennung da", async () => {
    const box = await openForm({ consent: { accountId: "7", contentVersion: 3, granted: false, ownConsentTasks: [], dataKinds: ["pages", "newKind" as never] }, preview: { ...PREVIEW, consentGranted: false } });
    await waitFor(() => expect(within(box).getByTestId("evnxt-kinds")).toHaveTextContent("newKind"));
  });

  // spec: CLOUD-010
  it("Bestätigungen: „Senden“ bleibt gesperrt, bis jede gegeben ist; der Dialog sagt, was fehlt", async () => {
    const box = await openForm({ preview: { ...PREVIEW, confirmations: ["login", "privateAddress"], incomplete: true, sensitiveUrls: 3 } });
    const button = await within(box).findByRole("button", { name: "Send" });
    await waitFor(() => expect(within(box).getByTestId("evnxt-ready")).toHaveTextContent("Confirm the notes above."));
    expect(button).toBeDisabled();
    expect(box).toHaveTextContent("This crawl is incomplete");
    expect(box).toHaveTextContent("3 addresses contain");
    const boxes = within(box).getAllByRole("checkbox");
    fireEvent.click(boxes[0]!);
    expect(button).toBeDisabled();
    fireEvent.click(boxes[1]!);
    expect(button).toBeEnabled();
    fireEvent.click(button);
    await waitFor(() => expect(fx.calls("evnxt.send")).toEqual([expect.objectContaining({ confirmed: ["login", "privateAddress"] })]));
  });

  // spec: CLOUD-010
  it("keine passende Website: evnxt öffnen und erneut prüfen", async () => {
    const box = await openForm({ preview: { ...PREVIEW, websites: [], preselected: null } });
    await waitFor(() => expect(within(box).getByTestId("evnxt-ready")).toHaveTextContent("There is no matching website in evnxt."));
    press("Open evnxt in the browser", box);
    await waitFor(() => expect(fx.calls("evnxt.openService")).toHaveLength(1));
    fx.preview = PREVIEW;
    press("Check again", box);
    await waitFor(() => expect(within(box).getByRole("button", { name: "Send" })).toBeEnabled());
  });

  // spec: CLOUD-010
  // spec: CLOUD-003
  it("Kontingent verbraucht und gesperrte Website", async () => {
    const box = await openForm({ preview: { ...PREVIEW, websites: [{ website: SITES[0]!, quotaBlocked: true }, { website: { ...SITES[1]!, uploadsAllowed: false }, quotaBlocked: false }] } });
    expect(await within(box).findByText(/^Quota used up\. It renews on/)).toBeVisible();
    expect(within(box).getByRole("button", { name: "Send" })).toBeDisabled();
    expect(within(box).getByRole("radio", { name: /shop\.example\.org/ })).toBeDisabled();
    expect(box).toHaveTextContent("Not enabled for this website in evnxt");
  });

  // spec: CLOUD-018
  it("ohne Quelltext: Grund und „Als Cloud Crawl neu starten…“; ohne HTML-Seite kein Angebot", async () => {
    render(<Header />);
    const box = await openForm({ preview: { ...PREVIEW, notSendable: "sourceNotStored", offersRestart: true, websites: [], account: null }, cloud: { ...installEvnxt(new MockCore()).cloud, startUrl: "https://example.org/", scope: "subdomains" } });
    expect(await within(box).findByText(/does not contain the source code of the pages/)).toBeVisible();
    expect(within(box).getByRole("button", { name: "Send" })).toBeDisabled();
    press("Restart as Cloud Crawl…", box);
    const start = await dialog("Start a Cloud Crawl");
    expect(fx.calls("evnxt.cloudCrawlPreview")).toEqual([{ configFromCrawl: CRAWL }]);
    core.handlers.set("crawl.start", () => ({ crawlId: "crawl-2", file: "/f/2.ospider" }));
    await waitFor(() => expect(within(start).getByRole("button", { name: "Start crawl" })).toBeEnabled());
    expect(fx.calls("crawl.start")).toHaveLength(0);
    press("Start crawl", start);
    await waitFor(() => expect(fx.calls("crawl.start")).toEqual([{ source: { kind: "spider", url: "https://example.org/" }, scope: "subdomains", cloudCrawl: true, configFromCrawl: CRAWL }]));
    fx.preview = { ...PREVIEW, notSendable: "noHtmlPages", offersRestart: false };
    act(() => openSend(CRAWL));
    const second = await dialog("Send to the cloud");
    expect(await within(second).findByText(/did not find any HTML page/)).toBeVisible();
    expect(within(second).queryByRole("button", { name: /Restart/ })).toBeNull();
  });

  it("Dienst nicht erreichbar: Angaben zum Crawl bleiben, der Fehler steht dabei", async () => {
    const box = await openForm({ preview: { ...PREVIEW, websites: [], accountError: evnxtError("connection_failed") } });
    expect(await within(box).findByText(/No connection to evnxt/)).toBeVisible();
    expect(box).toHaveTextContent("Alpha");
    expect(within(box).getByRole("button", { name: "Check again" })).toBeEnabled();
  });

  it("lehnt der Kern ab, bleibt das Formular mit dem Grund offen und liest den Stand neu", async () => {
    const box = await openForm();
    await waitFor(() => expect(within(box).getByRole("button", { name: "Send" })).toBeEnabled());
    fx.fail["evnxt.send"] = evnxtError("consent_missing");
    press("Send", box);
    expect(await within(box).findByText(/Your consent to sending is missing/)).toBeVisible();
    expect(fx.calls("evnxt.prepare")).toHaveLength(2);
  });

  // spec: CLOUD-012
  it("läuft das Senden an eine andere Website, nennt der Fehler sie und was danach geht", async () => {
    const box = await openForm();
    await waitFor(() => expect(within(box).getByRole("button", { name: "Send" })).toBeEnabled());
    fx.fail["evnxt.send"] = evnxtError("already_sending");
    act(() => useEvnxt.setState({ sends: [send({ websiteId: "36" })] }));
    press("Send", box);
    expect(await within(box).findByText("This crawl is being sent to shop.example.org right now. After that, you can send it to another website.")).toBeVisible();
  });

  // spec: CLOUD-014
  it("schon gesendet: Hinweis, dass Unverändertes nichts überträgt und nicht noch einmal zählt", async () => {
    const box = await openForm({ uploads: [upload()] });
    expect(await within(box).findByText(/has already been sent to this website .* does not count again/)).toBeVisible();
  });

  // spec: CLOUD-018
  // spec: UI-121
  it("auf Deutsch: Empfänger evnxt, Schreibweise ohne Bindestrich", async () => {
    await setLanguage("de");
    const box = await openForm({ preview: { ...PREVIEW, notSendable: "headersNotStored", offersRestart: true } });
    expect(await within(box).findByText(/keine Antwort-Header der Seiten/)).toBeVisible();
    expect(box).toHaveTextContent("Empfänger: evnxt, Konto Muster GmbH");
    expect(within(box).getByRole("button", { name: "Als Cloud Crawl neu starten…" })).toBeVisible();
  });
});

describe("Fortschritt (CLOUD-012)", () => {
  const show = async (s: ReturnType<typeof send>, over: Partial<EvnxtFixture> = {}) => {
    await host({ sends: [s], ...over });
    act(() => openProgress(CRAWL));
    return dialog("Sending to evnxt");
  };
  const state = (box: HTMLElement) => within(box).getByTestId("evnxt-send-state");

  // spec: CLOUD-012
  it("zeigt Schritt und Bytes; Abbrechen", async () => {
    const box = await show(send());
    expect(within(box).getByRole("listitem", { current: "step" })).toHaveTextContent("Upload");
    expect(within(box).getByTestId("evnxt-bytes")).toHaveTextContent("25.0 MB of 100 MB (25%)");
    expect(within(box).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "25");
    within(box).getByRole("button", { name: "Cancel sending" }).focus();
    press("Cancel sending", box);
    await waitFor(() => expect(fx.calls("evnxt.cancel")).toEqual([{ crawlId: CRAWL }]));
    fx.sends = [send({ state: "cancelled" })];
    act(() => fx.tick());
    expect(state(box)).toHaveTextContent("Sending was cancelled.");
    expect(state(box)).toHaveFocus();
  });

  // spec: CLOUD-012
  it("wartet: sagt, worauf, und lässt sich abbrechen", async () => {
    const box = await show(send({ waiting: true, phase: "preflight", totalBytes: null }));
    expect(state(box)).toHaveTextContent(/^Waiting:/);
    expect(within(box).getByRole("button", { name: "Cancel sending" })).toBeEnabled();
  });

  // spec: CLOUD-012
  it("angehalten mit nächstem Versuch: „Jetzt fortsetzen“ und „Verwerfen“", async () => {
    const box = await show(send({ halted: { reason: "connection", until: "2026-12-22T10:00:00Z" } }));
    expect(state(box)).toHaveTextContent("On hold: no connection to evnxt.");
    expect(box).toHaveTextContent("Next attempt:");
    press("Resume now", box);
    await waitFor(() => expect(fx.calls("evnxt.retryNow")).toEqual([{ crawlId: CRAWL }]));
    await waitFor(() => expect(within(box).getByRole("button", { name: "Discard" })).toBeEnabled());
    press("Discard", box);
    await waitFor(() => expect(fx.calls("evnxt.discard")).toEqual([{ crawlId: CRAWL, websiteId: "35" }]));
  });

  // spec: CLOUD-012
  it.each<EvnxtHaltReason>(["keyInvalid", "scopeMissing"])("angehalten wegen %s: Weg zum Konto, danach fortsetzen", async (reason) => {
    const box = await show(send({ state: "halted", halted: { reason, until: null }, error: evnxtError("key_revoked") }));
    expect(state(box)).toHaveTextContent("Connect the same account");
    press("Resume sending", box);
    await waitFor(() => expect(fx.calls("evnxt.resume")).toEqual([{ crawlId: CRAWL, websiteId: "35" }]));
    act(() => useEvnxt.setState({ sends: [send({ state: "halted", halted: { reason, until: null } })] }));
    press("Open API access", box);
    expect(useIntegrations.getState().dialog).toEqual({ kind: "evnxt" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  // spec: CLOUD-011
  it("Rückfrage zu Cookies: Fundstelle ohne Wert, senden oder nicht", async () => {
    const box = await show(send({ phase: "copy", question: [{ kind: "siteCookie", table: "page_html", column: "html", count: 2 }] }));
    expect(box).toHaveTextContent("Cookie value from the website: 2 in page_html.html");
    press("Do not send", box);
    await waitFor(() => expect(fx.calls("evnxt.answer")).toEqual([{ crawlId: CRAWL, send: false }]));
    await waitFor(() => expect(within(box).getByRole("button", { name: "Send anyway" })).toBeEnabled());
    press("Send anyway", box);
    await waitFor(() => expect(fx.calls("evnxt.answer")).toHaveLength(2));
  });

  // spec: CLOUD-011
  it("Rückfrage zu einem eigenen Header nennt seinen Namen und spricht nicht nur von Cookies", async () => {
    const box = await show(send({ phase: "copy", question: [{ kind: "ownHeader", label: "X-Env", table: "page_html", column: "html", count: 1 }, { kind: "siteCookie", table: "page_html", column: "html", count: 2 }] }));
    expect(state(box)).toHaveTextContent("contains values that may be confidential");
    expect(box).toHaveTextContent("Value of your own header X-Env: 1 in page_html.html");
    expect(box).toHaveTextContent("Cookie value from the website: 2 in page_html.html");
  });

  // spec: CLOUD-014
  it("Ende: übertragen ohne Zusage zur Dauer, schon vorhanden, gescheitert mit Fundstellen und erneutem Senden", async () => {
    const box = await show(send({ state: "sent", phase: "complete" }));
    expect(state(box)).toHaveTextContent("waiting to be evaluated");
    expect(state(box).textContent).not.toMatch(/soon|minute|hour|shortly/i);
    act(() => useEvnxt.setState({ sends: [send({ state: "alreadyThere" })], uploads: [upload()] }));
    expect(state(box)).toHaveTextContent("Nothing was transferred or counted.");
    press("Open in evnxt", box);
    await waitFor(() => expect(fx.calls("evnxt.openReport")).toEqual([{ crawlId: CRAWL, websiteId: "35" }]));
    act(() => useEvnxt.setState({ sends: [send({ state: "failed", error: evnxtError("secrets_found", { findings: [{ kind: "secret", label: "Majestic", table: "page_html", column: "html", count: 1 }] }) })] }));
    expect(box).toHaveTextContent("Not sent: the crawl data contains credentials.");
    expect(box).toHaveTextContent("Credentials from Majestic: 1 in page_html.html");
    press("Send again…", box);
    expect(await dialog("Send to the cloud")).toBeVisible();
  });

  // spec: CLOUD-012
  it("Statusleiste nur während des Sendens; am Ende eine Meldung mit dem Namen", async () => {
    core.handlers.set("crawls.list", () => [{ ...fixtureRows[0]!, crawl: { ...fixtureRows[0]!.crawl, crawlId: CRAWL, name: "Alpha" } }]);
    await host({ sends: [send(), send({ crawlId: "crawl-9", waiting: true })] });
    expect(await screen.findByTestId("evnxt-status")).toHaveTextContent("evnxt: Upload, 25% (+1 more)");
    fx.sends = [send({ state: "sent" })];
    act(() => fx.tick());
    expect(await screen.findByText("“Alpha” was sent to evnxt.")).toBeVisible();
    expect(screen.queryByTestId("evnxt-status")).toBeNull();
  });

  it("scheitert das Senden bei geschlossenem Dialog, führt die Meldung zum Grund", async () => {
    await host({ sends: [send()] });
    fx.sends = [send({ state: "failed", error: evnxtError("disk_full", { needed: 10, free: 1 }) })];
    act(() => fx.tick());
    const region = screen.getByRole("region", { name: "evnxt messages" });
    press("Details", region);
    expect(await dialog("Sending to evnxt")).toHaveTextContent("not enough disk space");
  });
});

describe("Crawl-Verwaltung (CLOUD-013, OUT-228)", () => {
  async function manage(over: Partial<EvnxtFixture>, pick: string | null = "Alpha") {
    const management = managementFixture();
    core = management.core;
    setClient(createClient(core.transport("main")));
    await host(over);
    useCrawlsDialog.setState({ open: true });
    render(<CrawlsHost desktop={management.desktop} />);
    const check = await screen.findByRole("checkbox", { name: `Select: ${pick ?? "Alpha"}` });
    if (pick) fireEvent.click(check);
    return check.closest("tr")!;
  }
  const id = (name = "Alpha") => fixtureRows.find((r) => r.crawl.name === name)!.crawl.crawlId;

  // spec: CLOUD-002
  it("ohne Verbindung weder Spalte noch Aktion noch Bereich", async () => {
    await manage({ status: DISCONNECTED });
    expect(screen.queryByRole("columnheader", { name: "Cloud" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Send to the cloud…" })).toBeNull();
    expect(screen.queryByTestId("evnxt-panel")).toBeNull();
  });

  // spec: CLOUD-013
  it("derselbe Crawl an zwei Websites ergibt zwei Zeilen mit eigenem Stand und eigenem Verweis", async () => {
    const row = await manage({ uploads: [
      upload({ crawlId: id() }), upload({ crawlId: id(), websiteId: "36", websiteDomain: "shop.example.org", standing: "transferred", hasReport: false, hasPreviousReport: true }),
    ] });
    expect(screen.getByRole("columnheader", { name: "Cloud" })).toBeVisible();
    await waitFor(() => expect(row.querySelectorAll(".os-evnxt-cell > li")).toHaveLength(2));
    const panel = screen.getByTestId("evnxt-panel");
    const items = panel.querySelectorAll<HTMLElement>("li[data-website]");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent("example.org: Ready");
    expect(items[0]).toHaveTextContent("Account: Muster GmbH");
    expect(items[1]).toHaveTextContent("shop.example.org: Uploaded, waiting for processing");
    // CLOUD-013, Nachtrag „lange Auswertungen“: nur solange gewartet wird, ohne Fortschrittsbalken und nie als Fehler.
    expect(items[1]).toHaveTextContent("Large crawls can take several hours; you can close OpenSpider in the meantime.");
    expect(items[0]).not.toHaveTextContent("several hours");
    expect(within(panel).queryByRole("progressbar")).toBeNull();
    expect(within(panel).queryByRole("alert")).toBeNull();
    press("Open in evnxt", items[0]!);
    await waitFor(() => expect(fx.calls("evnxt.openReport")).toEqual([{ crawlId: id(), websiteId: "35" }]));
    press("Open the previous evaluation", items[1]!);
    await waitFor(() => expect(fx.calls("evnxt.openReport")[1]).toEqual({ crawlId: id(), websiteId: "36", previous: true }));
  });

  // spec: CLOUD-012
  it("nach einem Neustart: „Senden fortsetzen“ und „Verwerfen“", async () => {
    await manage({ uploads: [upload({ crawlId: id(), standing: "halted", hasReport: false, canResume: true, canDiscard: true })] });
    const panel = await screen.findByTestId("evnxt-panel");
    press("Discard", panel);
    await waitFor(() => expect(fx.calls("evnxt.discard")).toHaveLength(1));
    await waitFor(() => expect(within(panel).getByRole("button", { name: "Resume sending" })).toBeEnabled());
    press("Resume sending", panel);
    expect(await dialog("Sending to evnxt")).toBeVisible();
    expect(fx.calls("evnxt.resume")).toEqual([{ crawlId: id(), websiteId: "35" }]);
  });

  // spec: CLOUD-012
  it("meldet das Fortsetzen, dass die CLI gerade sendet, steht der Grund am Eintrag", async () => {
    await manage({ uploads: [upload({ crawlId: id(), standing: "halted", hasReport: false, canResume: true, canDiscard: true })] });
    fx.fail["evnxt.resume"] = evnxtError("already_sending");
    press("Resume sending", await screen.findByTestId("evnxt-panel"));
    expect(await screen.findByText(/being sent right now\. After that/)).toBeVisible();
  });

  // spec: CLOUD-015
  it("„Senden ausstehend“ nennt den Grund und bietet „Erneut senden…“, auch neben einem früheren Upload", async () => {
    await manage({ uploads: [upload({ crawlId: id("Beta"), canDiscard: true, pending: { requestedAt: "2026-12-22T10:00:00Z", errorCode: "quota_exhausted" } })] }, "Beta");
    const panel = await screen.findByTestId("evnxt-panel");
    expect(panel).toHaveTextContent("example.org: Ready");
    expect(panel).toHaveTextContent("Sending pending since");
    expect(panel).toHaveTextContent("Quota used up.");
    press("Send again…", panel);
    expect(await dialog("Send to the cloud")).toBeVisible();
    expect(fx.calls("evnxt.prepare")).toEqual([{ crawlId: id("Beta") }]);
  });

  // spec: CLOUD-013
  it("ein Upload eines anderen Kontos nennt das Konto; „nicht mehr in evnxt“ ist kein Fehler", async () => {
    await manage({ uploads: [upload({ crawlId: id(), ownAccount: false, accountName: "Altes Konto", standing: "gone", hasReport: false })] });
    const panel = await screen.findByTestId("evnxt-panel");
    expect(panel).toHaveTextContent("No longer in evnxt");
    expect(panel).toHaveTextContent("Account: Altes Konto (not connected at the moment)");
    expect(within(panel).queryByRole("alert")).toBeNull();
  });

  // spec: CLOUD-010
  it("Aktion mit Grund deaktiviert, wenn der Crawl nicht abgeschlossen oder ein Listen-Crawl ist", async () => {
    const list = fixtureRows.find((r) => r.crawl.mode === "list")!;
    await manage({}, list.crawl.name);
    expect(screen.getByRole("button", { name: "Send to the cloud…" })).toBeDisabled();
    expect(screen.getByTestId("evnxt-panel")).toHaveTextContent(/from a URL list cannot be sent|crawl/);
  });

  // spec: CLOUD-013
  it("der Löschdialog sagt, dass der Upload in evnxt bleibt", async () => {
    const free = fixtureRows.find((r) => !r.locked && r.crawl.phase !== "running")!;
    await manage({ uploads: [upload({ crawlId: free.crawl.crawlId })] }, free.crawl.name);
    press("Delete");
    expect(await dialog("Delete")).toHaveTextContent("Uploads in evnxt are kept.");
  });
});

describe("Cloud Crawl starten (CLOUD-018)", () => {
  const startable = () => core.handlers.set("crawl.start", () => ({ crawlId: CRAWL, file: "/f/1.ospider" }));
  beforeEach(() => {
    core.handlers.set("crawl.validateStartUrl", (args) => ({ normalized: (args as { input: string }).input }));
    core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "t", config: {} }));
    startable();
  });

  // spec: CLOUD-018
  it("Auswahl ist aus; ohne sie startet der Crawl wie bisher", async () => {
    await host();
    render(<Header />);
    expect(await screen.findByRole("checkbox", { name: "Cloud Crawl" })).not.toBeChecked();
    press("Start");
    await waitFor(() => expect(fx.calls("crawl.start")).toEqual([{ source: { kind: "spider", url: "https://example.org/" }, scope: "domain" }]));
  });

  // spec: CLOUD-018
  it("gewählt: Startdialog mit Satz zum eigenen Rechner, Folge und Änderungen; keine Ortswahl; danach ist die Auswahl wieder aus", async () => {
    await host({ cloud: { ...installEvnxt(new MockCore()).cloud, robotsNotRespected: true } });
    render(<Header />);
    fireEvent.click(await screen.findByRole("checkbox", { name: "Cloud Crawl" }));
    press("Start");
    const box = await dialog("Start a Cloud Crawl");
    expect(box).toHaveTextContent("The crawl runs on this computer; keep it switched on until the crawl is finished.");
    expect(box).toHaveTextContent("The crawl file will be larger.");
    expect(within(box).queryByRole("radio")).toBeNull();
    const changes = await within(box).findByTestId("evnxt-changes");
    expect(changes).toHaveTextContent("Save the source code of the pages: on");
    expect(changes).toHaveTextContent("Retries after server errors: 2 instead of 0");
    expect(box).toHaveTextContent("Findings about robots.txt may therefore be missing");
    expect(fx.calls("crawl.start")).toHaveLength(0);
    press("Start crawl", box);
    await waitFor(() => expect(fx.calls("crawl.start")).toEqual([{ source: { kind: "spider", url: "https://example.org/" }, scope: "domain", cloudCrawl: true }]));
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "Cloud Crawl" })).not.toBeChecked());
  });

  // spec: CLOUD-018
  it("nach dem Ende bietet die App das Senden an, sendet aber nichts von selbst", async () => {
    await host();
    act(() => useEvnxt.setState({ cloudCrawls: [CRAWL] }));
    act(() => useSession.setState({ crawl: crawlStatus({ phase: "running" }) }));
    expect(screen.queryByText(/The Cloud Crawl has finished/)).toBeNull();
    act(() => useSession.setState({ crawl: crawlStatus({ phase: "completed" }) }));
    expect(await screen.findByText(/The Cloud Crawl has finished/)).toBeVisible();
    expect(fx.calls("evnxt.prepare")).toHaveLength(0);
    press("Send to the cloud…");
    expect(await dialog("Send to the cloud")).toBeVisible();
    expect(fx.calls("evnxt.send")).toHaveLength(0);
  });

  // spec: CLOUD-018
  // spec: UI-003
  it("mit geöffnetem Crawl warnt der Startdialog wie die Rückfrage, dass die Ansicht ersetzt wird; ohne Crawl nicht", async () => {
    await host();
    render(<Header />);
    act(() => useEvnxt.setState({ start: { url: "https://example.org/", scope: "domain" } }));
    const box = await dialog("Start a Cloud Crawl");
    const warning = "The previous results will be cleared from the view.";
    await waitFor(() => expect(within(box).getByRole("button", { name: "Start crawl" })).toBeEnabled());
    expect(box).not.toHaveTextContent(warning);
    act(() => useSession.setState({ crawl: crawlStatus({ phase: "completed" }) }));
    expect(box).toHaveTextContent(warning);
    expect(screen.queryByRole("dialog", { name: /Replace/ })).toBeNull();
    expect(within(box).getByRole("button", { name: "Start crawl" })).toBeEnabled();
  });

  // spec: CLOUD-018
  it("läuft gerade ein Crawl, sagt der Startdialog das und startet nicht", async () => {
    await host();
    useSession.setState({ crawl: crawlStatus({ phase: "running" }) });
    render(<Header />);
    act(() => useEvnxt.setState({ start: { configFromCrawl: "old" } }));
    const box = await dialog("Start a Cloud Crawl");
    expect(box).toHaveTextContent("A crawl is running.");
    expect(within(box).getByRole("button", { name: "Start crawl" })).toBeDisabled();
  });

  // spec: CLOUD-010
  it("Menüpunkt für den geöffneten Crawl: möglich bei „Completed“, sonst mit Grund", async () => {
    await host();
    const item = () => allMenuContributions().flatMap((c) => c.items).find((i) => i.id === "evnxt.send")!;
    expect(item().disabledReasonKey).toBe("evnxt-not-noCrawl");
    act(() => useSession.setState({ crawl: crawlStatus({ phase: "paused" }) }));
    expect(item().enabled?.({})).toBe(false);
    expect(item().disabledReasonKey).toBe("evnxt-not-paused");
    expect(runAction("evnxt.send")).toBe(false);
    act(() => useSession.setState({ crawl: crawlStatus({ phase: "completed" }) }));
    expect(item().enabled?.({})).toBe(true);
    act(() => { runAction("evnxt.send"); });
    expect(await dialog("Send to the cloud")).toBeVisible();
  });
});

// spec: UI-113
it("Escape schließt den Sendedialog, der Fokus kehrt zum Auslöser zurück", async () => {
  await host();
  const trigger = document.createElement("button");
  document.body.append(trigger);
  trigger.focus();
  act(() => openSend(CRAWL));
  await dialog("Send to the cloud");
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(trigger).toHaveFocus());
  trigger.remove();
  vi.restoreAllMocks();
});
