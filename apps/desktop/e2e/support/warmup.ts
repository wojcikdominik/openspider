// globalSetup (playwright.config.ts): lädt die Einstiegsseiten einmal, bevor der erste Test startet. Vite übersetzt Module erst beim
// ersten Abruf; ohne Vorladen fiele diese Übersetzung in die erste Messung der Zeitbudget-Spur (`<engine>-perf`, fix-budget-lane).
// Gemessen wird hier nichts. Schlägt das Vorladen fehl (z. B. Engine nicht installiert), läuft der Testlauf unverändert weiter.
import { chromium, webkit, type FullConfig } from "@playwright/test";

const PAGES = ["/", "/settings.html", "/viz.html"];

export default async function warmup(config: FullConfig): Promise<void> {
  const project = config.projects[0];
  const baseURL = project?.use.baseURL;
  if (!baseURL) return;
  const engine = project.use.defaultBrowserType === "webkit" ? webkit : chromium;
  const started = Date.now();
  try {
    const browser = await engine.launch();
    try {
      const page = await browser.newPage();
      for (const path of PAGES) {
        await page.goto(new URL(path, baseURL).toString(), { waitUntil: "load", timeout: 60_000 }).catch(() => undefined);
        await page.waitForLoadState("networkidle", { timeout: 60_000 }).catch(() => undefined);
      }
    } finally {
      await browser.close();
    }
    console.log(`[warmup] ${PAGES.join(", ")} vorgeladen in ${Date.now() - started} ms`);
  } catch (error) {
    console.log(`[warmup] übersprungen: ${error instanceof Error ? error.message : String(error)}`);
  }
}
