// M4-D02b: Hinweis „<Anbieter> pausiert bis <Uhrzeit> (Rate-Limit)“ in der API-Fortschrittsanzeige (08 AI-017, INTEG-007)
// aus `ai.runStatus` (Pausen der laufenden KI-Läufe, os-app `ai_run::run_status`); nur mit Schalter „KI (Vorschau)“, auch ohne
// verbundene Integration, de/en. Fixture: MockCore in der Form des Kerns.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, render, screen } from "@testing-library/react";
import { getFormatters, makeT, setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { MockCore } from "../../../../ipc/transport/mock";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../../ui/tokens/theme";
import { ApiProgress } from "../../../integrations/ApiProgress";
import { aiPauseHints } from "../../../integrations/progress";
import { setAiPreview } from "../../preview";

let core: MockCore;
let calls: string[];
const UNTIL = Date.now() + 60_000;

beforeEach(async () => {
  core = new MockCore();
  calls = [];
  core.handlers.set("api.status", () => []);
  core.handlers.set("ai.runStatus", () => {
    calls.push("ai.runStatus");
    return { running: true, awaitingConfirmation: false, pauses: [
      { provider: "openai", reason: "rateLimit", untilUnixMillis: UNTIL },
      { provider: "anthropic", reason: "circuitBreaker", untilUnixMillis: UNTIL },
    ] };
  });
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => { await setLanguage("en"); });
  useSession.setState({ ops: {}, crawl: { crawlId: "c1", phase: "completed" } as never });
});

afterEach(() => {
  cleanup();
  setClient(null);
  useSession.setState({ ops: {}, crawl: null });
});

describe("Rate-Limit-Hinweis", () => {
  // spec: AI-017 [M4]
  // spec: INTEG-007 [M4]
  it("formt den Hinweis je Anbieter nur für laufende Rate-Limit-Pausen (de/en)", () => {
    const time = (ms: number) => getFormatters("de").time(ms);
    const pauses = [
      { provider: "openai", reason: "rateLimit", untilUnixMillis: UNTIL },
      { provider: "anthropic", reason: "circuitBreaker", untilUnixMillis: UNTIL },
      { provider: "openrouter", reason: "rateLimit", untilUnixMillis: 1 },
    ];
    const name = (p: string) => ({ openai: "OpenAI" } as Record<string, string>)[p] ?? p;
    expect(aiPauseHints(makeT("de"), pauses, Date.now(), name, time)).toEqual([`OpenAI pausiert bis ${time(UNTIL)} (Rate-Limit)`]);
    expect(aiPauseHints(makeT("en"), pauses, Date.now(), name, time)).toEqual([`OpenAI paused until ${time(UNTIL)} (rate limit)`]);
  });

  // spec: AI-017 [M4]
  // spec: UI-004 [M4]
  it("zeigt den Hinweis in der API-Fortschrittsanzeige nur mit Schalter", async () => {
    const { unmount } = render(<ApiProgress />);
    await act(async () => { await new Promise((r) => setTimeout(r, 50)); });
    expect(screen.queryByTestId("ai-rate-limit")).toBeNull();
    expect(calls).toEqual([]);
    unmount();
    await act(async () => { await setAiPreview(true); });
    render(<ApiProgress />);
    const hint = await screen.findByTestId("ai-rate-limit");
    expect(hint).toHaveTextContent(`OpenAI paused until ${getFormatters("en").time(UNTIL)} (rate limit)`);
    expect(hint).not.toHaveTextContent("Anthropic");
  });
});
