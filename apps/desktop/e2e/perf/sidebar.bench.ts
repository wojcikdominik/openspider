import { test, expect } from "@playwright/test";
import { mkdir, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { performance as clock } from "node:perf_hooks";
import { startPerfBridge } from "./bridge";

// Each command gets its own bridge; a slow overview must not hide the other budgets.
// `first`: Budget für den ersten Aufruf. Nur die Übersicht hat eins (Ja des Nutzers vom 30.12.2026, K2-63): Beim ersten
// Aufruf zählt der Kern den Crawl einmal ganz (höchstens 15 s); 100 ms gelten für den schon gezählten Crawl.
for (const [name, budget, first] of [
  ["overview", 100, 15_000],
  ["issues", 100],
  ["siteStructure", 1000],
  ["responseTimes", 1000],
] as ReadonlyArray<
  readonly [
    "overview" | "issues" | "siteStructure" | "responseTimes",
    number,
    number?,
  ]
>) {
  // spec: UI-145
  test(`sidebar ${name}: independent RPC latency`, async ({ page }, info) => {
    test.setTimeout(45_000);
    const bridge = await startPerfBridge();
    let started: number | undefined;
    let running: { metric: string; budget: number } = { metric: "ms", budget };
    const result = {
      scenario: `sidebar-${name}`,
      engine: info.project.name,
      size: process.env.OS_PERF_ROWS === "5000000" ? "large" : "small",
      started_at: new Date().toISOString(),
      metrics: {} as Record<
        string,
        { value: number; budget: number; passed: boolean; completed: boolean }
      >,
      details: { error: "", scope: "Core RPC, excluding UI paint" },
      passed: false,
    };
    try {
      const fixture = resolve(
        process.env.OS_PERF_FIXTURE ?? "../../target/ui-perf.ospider",
      );
      await page.goto(
        `/e2e/perf/index.html?${new URLSearchParams({ bridge: bridge.url, fixture })}`,
      );
      await page.waitForFunction(() => window.uiPerf?.ready(), undefined, {
        timeout: 30_000,
      });
      const calls = [
        ...(first === undefined ? [] : [{ metric: "firstMs", budget: first }]),
        { metric: "ms", budget },
      ];
      for (running of calls) {
        started = clock.now();
        const value = await page.evaluate(
          (name) => window.uiPerf.rpcLatency(name),
          name,
        );
        result.metrics[running.metric] = {
          value,
          budget: running.budget,
          completed: true,
          passed: value <= running.budget,
        };
      }
      result.passed = Object.values(result.metrics).every((m) => m.passed);
    } catch (error) {
      result.details.error = String(error);
      if (started !== undefined)
        result.metrics[running.metric] = {
          value: clock.now() - started,
          budget: running.budget,
          completed: false,
          passed: false,
        };
    } finally {
      await mkdir(resolve("../../target/loadtest/raw"), { recursive: true });
      await writeFile(
        resolve(
          `../../target/loadtest/raw/${info.project.name}-sidebar-${name}.json`,
        ),
        JSON.stringify(result, null, 2),
      );
      await bridge.stop();
    }
    expect(result.passed, JSON.stringify(result)).toBe(true);
  });
}
