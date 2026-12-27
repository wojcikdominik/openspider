// M4-D04: Kennzeichen „AI“ im Issues-Tab (08 AI-041).
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { Providers } from "../../../app/Providers";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { IssueRow } from "../../../ipc/gen/IssueRow";
import { MockCore } from "../../../ipc/transport/mock";
import tick from "../../../ipc/__fixtures__/Tick.json";
import { useSession } from "../../../state/session";
import { Issues } from "./Issues";

const row = (id: string, tab: string, filter: string, detection?: string): IssueRow =>
  ({ id, tab, filter, type: "warning", priority: "high", count: 2, pct: 10, segmentShares: [], delta: null, ...(detection ? { detection } : {}) });

beforeEach(async () => {
  const core = new MockCore();
  core.handlers.set("sidebar.issues", () => [
    row("a", "AI Decisions", "Soft 404 / Placeholder (AI)", "AI"),
    row("b", "Page Titles", "Missing"),
  ]);
  setClient(createClient(core.transport()));
  useSession.setState({ seq: -1, crawl: tick.crawl as CrawlStatus, issuesVersion: 1 });
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); });

// spec: AI-041 [M4]
// spec: UI-064 [M4]
it("kennzeichnet nur Issues aus KI-Antworten", async () => {
  render(<Providers><Issues needsAnalysis={false} /></Providers>);
  const ai = (await screen.findByRole("button", { name: /Soft 404/ })).closest("tr")!;
  expect(ai.querySelector(".os-sidebar-detection")?.textContent).toBe("AI");
  const plain = screen.getByRole("button", { name: /Missing/ }).closest("tr")!;
  expect(plain.querySelector(".os-sidebar-detection")).toBeNull();
});
