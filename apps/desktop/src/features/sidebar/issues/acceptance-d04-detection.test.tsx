// Unabhängige Abnahme M4-D04 (Oberfläche): Kennzeichen „AI“ in der Issue-Liste der Seitenleiste – 08 AI-041, 05 UI-064.
// acceptance: independent
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { Providers } from "../../../app/Providers";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { IssueRow } from "../../../ipc/gen/IssueRow";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { Issues } from "./Issues";

const row = (over: Partial<IssueRow>): IssueRow => ({ id: "x", tab: "Page Titles", filter: "Missing", type: "issue", priority: "high", count: 3, pct: 10, segmentShares: [], ...over });
const AI = row({ id: "ai", tab: "AI Decisions", filter: "Soft 404 / Placeholder (AI)", type: "warning", count: 2, detection: "AI" });
const PLAIN = row({ id: "plain" });
let rows: IssueRow[];

beforeEach(async () => {
  const core = new MockCore();
  core.handlers.set("sidebar.issues", () => rows);
  setClient(createClient(core.transport()));
  useSession.setState({ seq: -1, crawl: { crawlId: "c-d04" } as never, issuesVersion: 1, sidebarVersion: 1, ops: {} });
  await setLanguage("en");
});
afterEach(() => {
  cleanup();
  setClient(null);
});

const line = (text: RegExp) => screen.getAllByRole("row").find((r) => text.test(r.textContent ?? ""))!;
/** Beschriftungen in der Zeile, die nur aus „AI“ bestehen. */
const marks = (r: HTMLElement) => [...r.querySelectorAll("*")].filter((e) => e.children.length === 0 && e.textContent?.trim() === "AI").length;

// spec: AI-041 [M4]
// spec: UI-064 [M4]
// acceptance: independent
it("kennzeichnet genau das Issue aus Antworten mit „AI“", async () => {
  rows = [PLAIN, AI];
  render(<Providers><Issues needsAnalysis={false} /></Providers>);
  await waitFor(() => expect(line(/Soft 404/)).toBeTruthy());
  expect(marks(line(/Soft 404/))).toBe(1);
  expect(marks(line(/Missing/))).toBe(0);
});

// spec: UI-064 [M4]
// acceptance: independent
it("ohne Issues aus Antworten erscheint kein Kennzeichen", async () => {
  rows = [PLAIN];
  render(<Providers><Issues needsAnalysis={false} /></Providers>);
  await waitFor(() => expect(line(/Missing/)).toBeTruthy());
  expect(screen.queryByText("AI", { exact: true })).toBeNull();
});
