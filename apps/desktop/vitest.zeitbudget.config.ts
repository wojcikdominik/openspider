import { defineConfig, mergeConfig } from "vitest/config";
import viteConfig from "./vite.config.ts";

// Zeitbudget-Spur für Vitest (fix-budget-lane, Entscheidung des Nutzers vom 30.11.2026): nur `*.zeitbudget.test.ts(x)`, eine Datei
// nach der anderen in einem einzigen Worker, damit keine parallele Last die Messung verfälscht. Grenzen unverändert.
// Umgebung wie vitest.config.ts; nicht von dort abgeleitet, weil mergeConfig die Listen `include`/`exclude` aneinanderhängt.
export default mergeConfig(
  viteConfig,
  defineConfig({
    test: {
      environment: "jsdom",
      setupFiles: ["./src/test-setup.ts"],
      globals: false,
      include: ["src/**/*.zeitbudget.test.{ts,tsx}"],
      exclude: ["e2e/**", "node_modules/**"],
      testTimeout: 30_000,
      hookTimeout: 30_000,
      fileParallelism: false,
      maxWorkers: 1,
    },
  }),
);
