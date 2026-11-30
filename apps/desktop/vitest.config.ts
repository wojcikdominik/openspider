import { defineConfig, mergeConfig } from "vitest/config";
import viteConfig from "./vite.config.ts";

export default mergeConfig(
  viteConfig,
  defineConfig({
    test: {
      environment: "jsdom",
      setupFiles: ["./src/test-setup.ts"],
      globals: false,
      include: ["src/**/*.test.{ts,tsx}"],
      // Zeitbudgets (Wanduhr gegen feste Grenze) laufen seriell in `npm run test:zeitbudget` (vitest.zeitbudget.config.ts).
      exclude: ["e2e/**", "node_modules/**", "src/**/*.zeitbudget.test.{ts,tsx}"],
      // Langsame CI-Runner (macOS Intel, Windows): großzügige Grenzen statt Flakes.
      testTimeout: 30_000,
      hookTimeout: 30_000,
    },
  }),
);
