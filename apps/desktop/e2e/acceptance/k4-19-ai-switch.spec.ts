// K4-19 (05 UI-004, Nachtrag 01.12.2026): Schalter „KI“ ab Release 1.1 standardmäßig an, ohne „(Vorschau)“.
// Echte Bridge wie eine neue Installation (`alphaAiDefault`: leerer Einstellungsordner, keine Testumgebung „aus“), Fixture-Site
// fx-ui-basic. Netzwerk-Wächter: ein lokaler HTTP-Server, auf den die Basis-URLs aller vier KI-Anbieter zeigen (INTEG-019,
// `OPENSPIDER_API_BASE_<ANBIETER>`, in Test-Builds der Bridge wirksam; die Bridge erbt die Umgebung des Workers); jeder KI-Request,
// der hinausginge, stünde in seinem Log. Kein Schlüssel, keine Einwilligung, nie ein echter Anbieter.
import { createServer, type IncomingMessage, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import type { Page } from "@playwright/test";
import { expect, test as alphaTest, type Alpha } from "../alpha/fixture";

// 05 UI-004, Nachtrag K4-106: in 1.1 drei KI-Tabs (vorher vier mit dem Platzhalter „AI“).
const AI_TABS = ["AI Decisions", "AI Suggestions", "AI Search"];

interface Guard {
  base: string;
  requests: string[];
  close(): Promise<void>;
}

/** Netzwerk-Wächter: nimmt jeden Request an (Antwort 503) und protokolliert Methode und Pfad. */
async function startGuard(): Promise<Guard> {
  const requests: string[] = [];
  const server: Server = createServer((req: IncomingMessage, res) => {
    requests.push(`${req.method} ${req.url}`);
    req.resume();
    res.writeHead(503, { "content-type": "application/json" });
    res.end('{"error":"k4-19 guard"}');
  });
  await new Promise<void>((ok) => server.listen(0, "127.0.0.1", ok));
  const { port } = server.address() as AddressInfo;
  return {
    base: `http://127.0.0.1:${port}`,
    requests,
    close: () => new Promise<void>((ok) => server.close(() => ok())),
  };
}

/**
 * Wächter je Worker, vor der Bridge des Tests gestartet (automatische Worker-Fixture): setzt `OPENSPIDER_API_BASE_<ANBIETER>` für
 * alle vier Anbieter und entfernt etwaige `OPENSPIDER_AI_KEY_<ANBIETER>` aus der Umgebung, die die Bridge erbt.
 */
const test = alphaTest.extend<object, { guard: Guard }>({
  guard: [
    async ({}, use) => {
      const guard = await startGuard();
      const paths: Record<string, string> = { OPENAI: "/openai/v1", ANTHROPIC: "/anthropic", OPENROUTER: "/openrouter/api/v1", OLLAMA: "/ollama" };
      for (const [p, path] of Object.entries(paths)) {
        process.env[`OPENSPIDER_API_BASE_${p}`] = `${guard.base}${path}`;
        delete process.env[`OPENSPIDER_AI_KEY_${p}`];
      }
      await use(guard);
      await guard.close();
    },
    { scope: "worker", auto: true },
  ],
});

test.use({ alphaAiDefault: true });

async function previewEnabled(alpha: Alpha): Promise<unknown> {
  return (await alpha.invoke<{ aiApp?: { previewEnabled?: unknown } }>("settings.get")).aiApp?.previewEnabled;
}

async function catalogAiTabs(alpha: Alpha): Promise<string[]> {
  const tabs = await alpha.invoke<{ id: string }[]>("catalog.tabs");
  return tabs.map((t) => t.id).filter((id) => AI_TABS.includes(id)).sort();
}

async function customGroupLabels(page: Page): Promise<string[]> {
  await page.locator('.u34-nav [data-group="custom"] .u34-nav-button').click();
  const bar = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ });
  await expect(bar.getByRole("tab").first()).toBeVisible();
  return bar.getByRole("tab").allInnerTexts();
}

// spec: UI-004 [M4]
// Erstes Kriterium: neue Installation → Schalter „KI“ an, die vier KI-Tabs und die KI-Einstellungen sind sichtbar.
// Drittes Kriterium: Beschriftung „AI“ (en) bzw. „KI“ (de), kein „(Preview)“/„(Vorschau)“ im Einstellungsfenster.
test("a new installation shows the switch on, the four AI tabs and the AI settings", async ({ alpha }) => {
  test.setTimeout(60_000);
  const { page } = alpha;
  await alpha.open();
  expect(await previewEnabled(alpha)).toBe(true);
  expect(await catalogAiTabs(alpha)).toEqual([...AI_TABS].sort());
  const labels = await customGroupLabels(page);
  for (const tab of AI_TABS) expect(labels).toContain(tab);

  const settings = await alpha.openSettings();
  const nav = settings.getByRole("tablist", { name: "Settings sections" });
  await expect(nav.getByRole("tab", { name: "AI", exact: true })).toBeVisible();
  await nav.getByRole("tab", { name: "General", exact: true }).click();
  await expect(settings.getByRole("switch", { name: "AI", exact: true })).toBeChecked();
  await expect(settings.getByText(/\((Preview|preview|Vorschau)\)/)).toHaveCount(0);
  expect(alpha.consoleErrors).toEqual([]);
});

// spec: UI-004 [M4]
// spec: AI-009
// spec: AI-018
// Erstes Kriterium und Sicherheitsnetz: ohne Schlüssel und Einwilligung sendet ein Crawl keinen KI-Request (Netzwerk-Wächter) –
// mit dem Standardprofil und mit einem Profil mit aktiver Frage.
test("without key and consent a crawl sends no AI request, also with active questions", async ({ alpha, guard }) => {
  test.setTimeout(120_000);
  guard.requests.length = 0;
  {
    await alpha.open();
    expect(await previewEnabled(alpha)).toBe(true);

    // Standardprofil.
    await alpha.startFromHeader();
    await alpha.waitCompleted();
    expect(guard.requests).toEqual([]);

    // Profil mit aktiver Frage (Seitenfrage nach AI-030), weiterhin ohne Schlüssel und Einwilligung.
    await alpha.useProfile("k4-19-questions", {
      ai: {
        enabled: true,
        questions: [{ id: "k419-e2e", version: "1.0.0", name: "K4-19 E2E", type: "predicate", instructions: "Is this a product page?", subject: "page", inputs: ["url", "title"] }],
        active_questions: ["k419-e2e"],
      },
    });
    await alpha.startFromHeader();
    await alpha.waitCompleted();
    // Die KI-Warteschlange entscheidet nach dem Crawl-Ende weiter; kurz nachsehen, ob doch noch etwas hinausgeht.
    await alpha.page.waitForTimeout(3_500);
    expect(guard.requests).toEqual([]);
    expect(await previewEnabled(alpha)).toBe(true);
  }
});
