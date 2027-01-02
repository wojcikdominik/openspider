import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { setLanguage } from "../../i18n";
import { useSession } from "../../state/session";
import { setupHeader, tick } from "../header/fixtures/setup";
import { Statusbar } from "./Statusbar";

beforeEach(async () => { setupHeader(); await setLanguage("de"); });
afterEach(cleanup);

// spec: UI-013
// The layout itself is measured in e2e/polish/filter-anzeige.spec.ts; here: which fields may give way, and what they keep.
it("shortens only the labels of Verbleibend, Arbeits-Threads and Crawl-Datei and keeps value and full text", () => {
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, queued: 800, activeThreads: 5, fileBytes: 1_250_000 } });
  render(<Statusbar />);
  const fields = [...screen.getByTestId("crawl-status").querySelectorAll<HTMLElement>(".os-status-scroll > .os-status-yield")];
  expect(fields.map((f) => f.firstChild!.textContent)).toEqual(["Verbleibend:", "Arbeits-Threads:", "Crawl-Datei:"]);
  expect(fields.slice(0, 2).map((f) => f.lastChild!.textContent)).toEqual([" 800", " 5"]);
  expect(fields[2]!.lastChild!.textContent).toMatch(/^ \d.* MB$/);
  for (const field of fields) expect(field.title).toBe(field.textContent);
  // The memory field is one plain text and never shortened.
  expect(screen.getByText(/^Speicher: /)).not.toHaveClass("os-status-yield");
  const css = readFileSync(resolve("src/features/statusbar/statusbar.css"), "utf8");
  expect(css).toMatch(/\.os-status-yield \{ display: grid; grid-template-columns: minmax\([^;]*auto\) max-content; \}/);
});
