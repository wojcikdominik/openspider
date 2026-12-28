import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, render } from "@testing-library/react";
import { createClient, setClient } from "../../ipc/client";
import { comparisonFixture, session, snapshot } from "../compare/fixtures/out-compare/core";
import { useComparison } from "../compare/model";
import { TopTabs } from "./TopTabs";

afterEach(() => { cleanup(); useComparison.setState({ session: null, snapshot: null }); setClient(null); vi.restoreAllMocks(); });

// spec: UI-004
// spec: OUT-140
// The rows themselves are measured in e2e/polish/anzeige-2.spec.ts; here: only an open comparison may move its buttons down.
it("lets the comparison buttons take a row of their own instead of narrowing the navigation", () => {
  setClient(createClient(comparisonFixture().core.transport()));
  const strip = () => container.querySelector(".os-compare-tab-strip")!;
  const { container } = render(<TopTabs />);
  expect(strip()).not.toHaveClass("os-compare-tab-strip-open");
  act(() => useComparison.setState({ session, snapshot }));
  expect(strip()).toHaveClass("os-compare-tab-strip-open");
  const css = readFileSync(resolve("src/features/compare/compare.css"), "utf8");
  expect(css).toMatch(/\.os-compare-tab-strip-open \{ flex-wrap: wrap;/);
  expect(css).toMatch(/\.os-compare-tab-strip-open > \.u10-top-tabs \{ flex: 1 1 min\(100%, \d+px\);/);
});
