// „Projekt löschen“ und Änderungen anderer Prozesse in der Crawl-Verwaltung (OUT-287, OUT-150).
import { afterEach, beforeEach, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import { useSession } from "../../state/session";
import { CrawlsHost } from "./CrawlsHost";
import { managementFixture } from "./fixtures/core";
import { useCrawlsDialog } from "./model";

let fixture: ReturnType<typeof managementFixture>;
const calls = (cmd: string) => fixture.core.calls.filter((c) => c.cmd === cmd);
const plain = (el: HTMLElement) => el.textContent?.replace(/[\u2066-\u2069]/g, "") ?? "";
const button = (name: string) => screen.getByRole("button", { name });
const pick = (name: string) => fireEvent.click(within(screen.getByRole("treegrid", { name: "Projects" })).getByText(new RegExp(name)));

beforeEach(async () => {
  fixture = managementFixture();
  setClient(createClient(fixture.core.transport("main")));
  useSession.setState({ crawl: null, ops: {} });
  await setLanguage("en");
  useCrawlsDialog.setState({ open: true });
  render(<CrawlsHost desktop={fixture.desktop} />);
  await screen.findByRole("checkbox", { name: "Select: Alpha" });
});
afterEach(() => {
  cleanup();
  setClient(null);
  useCrawlsDialog.setState({ open: false });
});

// spec: OUT-287
it("deletes a project with its crawls only after a confirmation that names number, space and comparisons", async () => {
  expect(button("Delete project")).toBeDisabled();
  pick("Kunde A");
  fireEvent.click(button("Delete project"));
  const dialog = screen.getByRole("dialog", { name: "Delete project" });
  expect(plain(dialog)).toContain("Delete project “Kunde A” with all 2 crawls in it and free 3.07 KB?");
  expect(await within(dialog).findByText("Kunde A – Alpha vs Beta")).toBeVisible();
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(calls("projects.delete")).toHaveLength(0);

  fireEvent.click(button("Delete project"));
  fireEvent.click(within(screen.getByRole("dialog", { name: "Delete project" })).getByRole("button", { name: "Delete project" }));
  await waitFor(() => expect(calls("projects.delete").map((c) => c.args)).toEqual([{ id: "a", withCrawls: true }]));
});

// spec: OUT-287
it("an empty project is deleted without crawls; a locked one cannot be deleted", async () => {
  fireEvent.click(button("Create project"));
  fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Leer" } });
  fireEvent.click(button("Apply"));
  await waitFor(() => expect(button("Delete project")).toBeEnabled());
  fireEvent.click(button("Delete project"));
  const dialog = screen.getByRole("dialog", { name: "Delete project" });
  expect(plain(dialog)).toContain("Delete project “Leer”? It contains no crawls.");
  fireEvent.click(within(dialog).getByRole("button", { name: "Delete project" }));
  await waitFor(() => expect(calls("projects.delete").map((c) => c.args)).toEqual([{ id: "project-3", withCrawls: false }]));
});

// spec: OUT-287
it("a locked project keeps the button disabled and says why", () => {
  pick("Archiv");
  expect(button("Delete project")).toBeDisabled();
  expect(button("Delete project").parentElement).toHaveAttribute("title", "Locked projects and projects with locked or running crawls cannot be deleted.");
});

// spec: OUT-150, OUT-228
it("the delete dialog of a crawl names the comparisons that become unavailable", async () => {
  fireEvent.click(screen.getByRole("checkbox", { name: "Select: Alpha" }));
  fireEvent.click(button("Delete"));
  const dialog = screen.getByRole("dialog", { name: "Delete" });
  expect(await within(dialog).findByText("Kunde A – Alpha vs Beta")).toBeVisible();
  expect(calls("crawls.delete")).toHaveLength(0);
});

// spec: OUT-287
it("shows changes of another process without a click and reloads only when the index changed", async () => {
  expect(calls("crawls.list")).toHaveLength(1);
  await waitFor(() => expect(calls("crawls.generation").length).toBeGreaterThan(1), { timeout: 5000 });
  expect(calls("crawls.list")).toHaveLength(1);
  fixture.changeOutside((rows) => rows.map((r) => (r.crawl.name === "Beta" ? { ...r, crawl: { ...r.crawl, name: "Von der CLI" } } : r)));
  expect(await screen.findByRole("checkbox", { name: "Select: Von der CLI" }, { timeout: 5000 })).toBeVisible();
  expect(calls("crawls.list")).toHaveLength(2);
});
