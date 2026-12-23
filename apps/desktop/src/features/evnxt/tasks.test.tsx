import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import type { TaskDef } from "../../ipc/gen/TaskDef";
import { MockCore } from "../../ipc/transport/mock";
import { TaskEditor } from "../tasks/TaskEditor";
import { TaskHistory } from "../tasks/TasksHost";
import { duplicateTask, newTask } from "../tasks/model";
import { CONNECTED, CONSENT, DISCONNECTED, installEvnxt, SITES, type EvnxtFixture } from "./fixtures/core";
import { bestWebsite, matchesDomain } from "./model";
import { reloadEvnxt, resetEvnxt } from "./store";

let core: MockCore;
let fx: EvnxtFixture;
const base: TaskDef = { ...newTask(), id: "t1", name: "Nightly", crawl: { ...newTask().crawl, source: { kind: "spider", url: "https://www.shop.example.org/" } } };

async function edit(task: TaskDef, over: Partial<EvnxtFixture> = {}) {
  fx = installEvnxt(core, over);
  await act(() => reloadEvnxt());
  render(<TaskEditor initial={task} onClose={vi.fn()} onSaved={vi.fn()} />);
  fireEvent.click(await screen.findByRole("tab", { name: "Exports" }));
  fireEvent.click(await screen.findByRole("tab", { name: "Local files" }));
}
const save = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(core.calls.some((c) => c.cmd === "tasks.save")).toBe(true));
  return (core.calls.find((c) => c.cmd === "tasks.save")!.args as { task: TaskDef }).task;
};

beforeEach(async () => {
  resetEvnxt();
  core = new MockCore();
  for (const cmd of ["mail.listAccounts", "export.presetList", "auth.listProfiles", "tasks.validate"]) core.handlers.set(cmd, () => []);
  core.handlers.set("tasks.save", () => ({ id: "t1", registered: true }));
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); });

// spec: CLOUD-002
// spec: CLOUD-015
it("ohne Verbindung kein Abschnitt; eine vorhandene Angabe bleibt beim Speichern erhalten", async () => {
  const evnxt = { website: "35", acceptPublishWarning: true };
  await edit({ ...base, evnxt }, { status: DISCONNECTED });
  expect(screen.queryByTestId("evnxt-task")).toBeNull();
  expect((await save()).evnxt).toEqual(evnxt);
});

// spec: CLOUD-015
it("einschalten wählt die passende Website mit der längsten Domain; Bestätigung ist aus und sichtbar", async () => {
  await edit(base);
  const box = await screen.findByTestId("evnxt-task");
  expect(within(box).getByRole("checkbox")).not.toBeChecked();
  fireEvent.click(within(box).getByRole("checkbox"));
  expect(box).toHaveTextContent("Recipient: evnxt, account Muster GmbH");
  expect(box).toHaveTextContent("Every upload counts towards the quota.");
  expect(within(box).getByRole("combobox")).toHaveValue("36");
  fireEvent.change(within(box).getByRole("combobox"), { target: { value: "35" } });
  const accept = within(box).getByRole("checkbox", { name: /Send even if the crawl was logged in/ });
  expect(accept).not.toBeChecked();
  fireEvent.click(accept);
  expect((await save()).evnxt).toEqual({ website: "35", acceptPublishWarning: true });
});

// spec: CLOUD-015
it("ausschalten entfernt die Angabe", async () => {
  await edit({ ...base, evnxt: { website: "35", acceptPublishWarning: false } });
  fireEvent.click(await screen.findByRole("checkbox", { name: "Send finished crawls of this task to evnxt" }));
  expect((await save()).evnxt).toBeNull();
});

// spec: CLOUD-017
it("fehlende Zustimmung: Hinweis, Übersicht, Zustimmen", async () => {
  await edit({ ...base, evnxt: { website: "35", acceptPublishWarning: false } }, { consent: { ...CONSENT, granted: false } });
  fireEvent.click(await screen.findByRole("button", { name: "Read and agree…" }));
  const flow = await screen.findByRole("dialog", { name: "Send crawl data to evnxt" });
  expect(fx.calls("evnxt.consentGrant")).toHaveLength(0);
  fireEvent.click(within(flow).getByRole("button", { name: "Agree" }));
  await waitFor(() => expect(fx.calls("evnxt.consentGrant")).toEqual([{ accountId: "7", contentVersion: 2 }]));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Read and agree…" })).toBeNull());
});

// spec: CLOUD-015
it("Listenmodus, unpassende und unbekannte Website", async () => {
  await edit({ ...base, crawl: { ...base.crawl, source: { kind: "list", path: "/l.txt" } } });
  expect(within(await screen.findByTestId("evnxt-task")).getByRole("checkbox")).toBeDisabled();
  expect(screen.getByText(/Crawls from a URL list cannot be sent to evnxt/)).toBeVisible();
  cleanup();
  await edit({ ...base, crawl: { ...base.crawl, source: { kind: "spider", url: "https://notexample.org/" } }, evnxt: { website: "example.org", acceptPublishWarning: false } }, { status: { ...CONNECTED, websites: null } });
  await waitFor(() => expect(fx.calls("evnxt.refresh")).toHaveLength(1));
  expect(await screen.findByText(/The start URL does not belong to example\.org\. The task will not start like this/)).toBeVisible();
  expect(within(screen.getByTestId("evnxt-task")).getByRole("combobox")).toHaveValue("35");
});

// spec: CLOUD-015
it("eigene Einwilligung der Aufgabe: sichtbar, kein falscher Hinweis auf fehlende Zustimmung; Aus- und Einschalten lässt sie stehen", async () => {
  const own = { accountId: CONSENT.accountId!, contentVersion: CONSENT.contentVersion };
  await edit({ ...base, evnxt: { website: "35", acceptPublishWarning: false, consent: own } }, { consent: { ...CONSENT, granted: false } });
  expect(await screen.findByTestId("evnxt-task-own-consent")).toHaveTextContent("This task has its own consent for the account Muster GmbH.");
  expect(screen.queryByText(/Without your consent the task does not start/)).toBeNull();
  const toggle = screen.getByRole("checkbox", { name: "Send finished crawls of this task to evnxt" });
  fireEvent.click(toggle);
  expect(screen.queryByTestId("evnxt-task-own-consent")).toBeNull();
  fireEvent.click(toggle);
  expect(screen.getByTestId("evnxt-task-own-consent")).toBeVisible();
});

// spec: CLOUD-015
// spec: CLOUD-017
it.each([["anderes Konto", { accountId: "99", contentVersion: CONSENT.contentVersion }], ["ältere Liste", { accountId: CONSENT.accountId!, contentVersion: CONSENT.contentVersion - 1 }]])(
  "eigene Einwilligung für %s zählt nicht: Grund und Hinweis auf fehlende Zustimmung", async (_, consent) => {
    await edit({ ...base, evnxt: { website: "35", acceptPublishWarning: false, consent } }, { consent: { ...CONSENT, granted: false } });
    expect(await screen.findByTestId("evnxt-task-own-consent")).toHaveTextContent("does not apply to the account Muster GmbH");
    expect(screen.getByText(/Without your consent the task does not start/)).toBeVisible();
  });

// spec: CLOUD-015
it("eine duplizierte Aufgabe übernimmt die eigene Einwilligung nicht", () => {
  const copy = duplicateTask({ ...base, evnxt: { website: "35", acceptPublishWarning: true, consent: { accountId: "7", contentVersion: 2 } } }, "Kopie");
  expect(copy).toMatchObject({ id: null, name: "Kopie", evnxt: { website: "35", acceptPublishWarning: true } });
  expect(copy.evnxt).not.toHaveProperty("consent");
  expect(duplicateTask(base, "Kopie").evnxt).toBeUndefined();
});

// spec: CLOUD-010
it("Zuordnung an der Punktgrenze, ohne www.", () => {
  expect(matchesDomain("https://www.example.org/", "example.org")).toBe(true);
  expect(matchesDomain("https://shop.example.org/", "example.org")).toBe(true);
  expect(matchesDomain("https://notexample.org/", "example.org")).toBe(false);
  expect(matchesDomain("https://müller.example/", "xn--mller-kva.example")).toBe(true);
  expect(bestWebsite(SITES, "https://shop.example.org/")).toBe("36");
  expect(bestWebsite(SITES, "")).toBeNull();
});

// spec: CLOUD-015
it("der Verlauf nennt das Ergebnis des Sendens mit eigenem Text", async () => {
  fx = installEvnxt(core);
  await act(() => reloadEvnxt());
  const run = { taskId: "t1", startedAt: "2026-12-22T01:00:00Z", endedAt: null, state: "succeeded", exports: [] };
  core.handlers.set("tasks.history", () => [
    { ...run, runId: "1", evnxt: { website: "35", state: "sent" } }, { ...run, runId: "2", evnxt: { website: "35", state: "failed", error: "quota_exhausted", message: "service words" } },
  ]);
  render(<TaskHistory id="t1" onClose={vi.fn()} />);
  expect(await screen.findByText("Sent to evnxt.")).toBeVisible();
  expect(screen.getByText(/Not sent to evnxt: Quota used up\./)).toBeVisible();
  expect(screen.queryByText(/service words/)).toBeNull();
});
