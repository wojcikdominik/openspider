// acceptance: independent
// Unabhängige Abnahme zu CRAWL-130, Nachtrag 28.12.2026 „Crawl wird abgeschlossen“ (Vitest, jsdom, simulierte Zeit).
// Erwartungen allein aus der Spec (docs/spec/01-crawl.md CRAWL-130, docs/spec/05-ui.md UI-013):
// - Gilt `finishing` seit weniger als 1 s, steht dort weiter „Läuft“, danach „Crawl wird abgeschlossen“ („Finishing crawl“).
// - Die Restzeit ist dann „–“.
// - „Pause“ und „Stopp“ sind in dieser Phase nicht bedienbar; der Hinweis am Knopf nennt den Grund.
// - Im Endzustand und beim Pausieren gilt nichts davon.
// Zwischen zwei Anstrichen der Statusleiste dürfen 250 ms liegen (UI-013): geprüft wird bis 900 ms und ab 1,5 s.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { Header } from "../header/Header";
import { setupHeader, tick } from "../header/fixtures/setup";
import { setClient } from "../../ipc/client";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import { useSession } from "../../state/session";
import { setLanguage } from "../../i18n";
import { runAction } from "../../ui/actions";
import { Statusbar } from "./Statusbar";

const TEXT = {
  de: { running: "Läuft", finishing: "Crawl wird abgeschlossen", completed: "Fertig", eta: "Restzeit: –", pause: /^Paus/, stop: /^Stop/, resume: "Fortsetzen" },
  en: { running: "Running", finishing: "Finishing crawl", completed: "Completed", eta: "Time remaining: –", pause: /^Paus/, stop: /^Stop/, resume: "Resume" },
} as const;
type Lang = keyof typeof TEXT;
const LANGS = ["de", "en"] as const;

let core: ReturnType<typeof setupHeader>;
let seq = 0;
beforeEach(() => { core = setupHeader(); seq = tick.seq; vi.useFakeTimers(); });
afterEach(() => { cleanup(); setClient(null); vi.useRealTimers(); });

const advance = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const send = (patch: Partial<CrawlStatus>) => act(() => { useSession.getState().applyTick({ ...tick, seq: ++seq, crawl: { ...tick.crawl!, ...patch } }); });
/** Alle Abrufe sind fertig, nur der Abschluss wird noch geschrieben. */
const ENDING: Partial<CrawlStatus> = { phase: "running", finishing: true, activeThreads: 0 };

/** Kopfleiste und Statusleiste mit laufendem Crawl; der letzte Anstrich liegt länger als 250 ms zurück. */
async function mount(lang: Lang) {
  await act(async () => { await setLanguage(lang); });
  render(<><Header /><Statusbar /></>);
  send({ finishing: false });
  await advance(1000);
  expect(phase()).toBe(TEXT[lang].running);
}

const phase = () => screen.getByTestId("crawl-phase").textContent;
const bar = () => within(screen.getByTestId("crawl-status"));
const card = () => document.querySelector<HTMLElement>(".os-status-card")!;
const pause = (lang: Lang) => screen.getByRole("button", { name: TEXT[lang].pause });
const stop = (lang: Lang) => screen.getByRole("button", { name: TEXT[lang].stop });
const locked = (button: HTMLElement) => button.hasAttribute("disabled") || button.getAttribute("aria-disabled") === "true";
const controlCalls = () => core.calls.filter((c) => ["crawl.pause", "crawl.stop", "crawl.resume"].includes(c.cmd));

/** Der Hinweis am Knopf, gleich auf welchem Weg: title, Beschreibung für Hilfstechnik oder Tooltip (Zeiger, Tastatur). */
async function hintOf(button: HTMLElement): Promise<string> {
  const parts: string[] = [];
  for (let el: HTMLElement | null = button; el && el.tagName !== "FORM"; el = el.parentElement) {
    parts.push(el.getAttribute("title") ?? "", el.getAttribute("aria-description") ?? "");
    for (const id of (el.getAttribute("aria-describedby") ?? "").split(/\s+/).filter(Boolean)) parts.push(document.getElementById(id)?.textContent ?? "");
    const target = el;
    act(() => {
      fireEvent.keyDown(document.body, { key: "Tab", code: "Tab" });
      fireEvent.keyUp(document.body, { key: "Tab", code: "Tab" });
      target.focus();
      fireEvent.pointerEnter(target, { pointerType: "mouse" });
      fireEvent.mouseEnter(target);
    });
    await advance(1000);
    parts.push(...screen.queryAllByRole("tooltip").map((tip) => tip.textContent ?? ""));
    act(() => { target.blur(); fireEvent.pointerLeave(target, { pointerType: "mouse" }); fireEvent.mouseLeave(target); });
    await advance(1000);
  }
  return parts.map((p) => p.trim()).filter(Boolean).join(" ");
}

// spec: CRAWL-130
// spec: UI-013
// acceptance: independent
it.each(LANGS)("Statusleiste und Statuskarte (%s): unter 1 s „Läuft“, danach der Abschlusstext und die Restzeit „–“", async (lang) => {
  await mount(lang);
  const text = TEXT[lang];
  // Der Kern meldet weiter alle 100 ms; die Restzeit im Tick bleibt absichtlich gesetzt.
  for (let ms = 0; ms < 900; ms += 100) {
    send({ ...ENDING, etaS: 20 });
    await advance(100);
    expect(phase()).toBe(text.running);
    expect(card()).toHaveTextContent(text.running);
    expect(document.body).not.toHaveTextContent(text.finishing);
  }
  for (let ms = 900; ms < 1500; ms += 100) {
    send({ ...ENDING, etaS: 20 });
    await advance(100);
  }
  expect(phase()).toBe(text.finishing);
  expect(bar().getByText(text.eta)).toBeVisible();
  expect(card()).toHaveTextContent(text.finishing);
  expect(card()).not.toHaveTextContent(text.running);
  expect(card()).toHaveTextContent(/(Restzeit|Remaining): –/);
});

// spec: CRAWL-130
// acceptance: independent
it("der Text erscheint nach 1 s auch ohne weiteren Tick", async () => {
  await mount("de");
  send(ENDING);
  await advance(900);
  expect(phase()).toBe("Läuft");
  await advance(600);
  expect(phase()).toBe("Crawl wird abgeschlossen");
});

// spec: CRAWL-130
// acceptance: independent
it("ein kleiner Crawl flackert nicht: Abschluss unter 1 s zeigt den Text zu keiner Zeit", async () => {
  await mount("de");
  send(ENDING);
  for (let ms = 0; ms < 800; ms += 50) {
    await advance(50);
    expect(document.body).not.toHaveTextContent("Crawl wird abgeschlossen");
  }
  send({ phase: "completed", endReason: "queue_empty", finishing: false, queued: 0, percent: 100, etaS: null });
  for (let ms = 0; ms < 3000; ms += 50) {
    await advance(50);
    expect(document.body).not.toHaveTextContent("Crawl wird abgeschlossen");
  }
  expect(phase()).toBe("Fertig");
});

// spec: CRAWL-130
// acceptance: independent
it("die Sekunde zählt je Crawl neu: ein neuer Crawl erbt die Zeit des vorigen nicht", async () => {
  await mount("de");
  send(ENDING);
  await advance(700);
  send({ crawlId: "crawl-2", finishing: false });
  await advance(300);
  send({ ...ENDING, crawlId: "crawl-2" });
  await advance(900);
  expect(phase()).toBe("Läuft");
  await advance(600);
  expect(phase()).toBe("Crawl wird abgeschlossen");
});

// spec: CRAWL-130
// acceptance: independent
it.each(LANGS)("„Pause“ und „Stopp“ (%s) sind gesperrt, mit Begründung am Knopf; auch das Tastenkürzel sendet nichts", async (lang) => {
  await mount(lang);
  expect(locked(pause(lang))).toBe(false);
  expect(locked(stop(lang))).toBe(false);
  const before = [await hintOf(pause(lang)), await hintOf(stop(lang))];

  send(ENDING);
  await advance(1500);
  expect(phase()).toBe(TEXT[lang].finishing);
  for (const [index, find] of [pause, stop].entries()) {
    const button = find(lang);
    expect(locked(button)).toBe(true);
    fireEvent.click(button);
    const hint = await hintOf(button);
    expect(hint, "der Hinweis am Knopf nennt den Grund").not.toBe("");
    expect(hint, "der Grund steht nur in der Abschlussphase da").not.toBe(before[index]);
  }
  act(() => { runAction("crawl.pause"); });
  await advance(100);
  expect(controlCalls()).toEqual([]);
});

// spec: CRAWL-130
// acceptance: independent
it.each(LANGS)("Endzustand (%s): der Abschlusstext weicht dem Zustand, die Knöpfe folgen ihm", async (lang) => {
  await mount(lang);
  send(ENDING);
  await advance(1500);
  expect(phase()).toBe(TEXT[lang].finishing);
  send({ phase: "completed", endReason: "queue_empty", finishing: false, queued: 0, percent: 100, etaS: null });
  await advance(1000);
  expect(phase()).toBe(TEXT[lang].completed);
  expect(document.body).not.toHaveTextContent(TEXT[lang].finishing);
  expect(screen.queryByRole("button", { name: TEXT[lang].pause })).toBeNull();
});

// spec: CRAWL-130
// acceptance: independent
it("ohne `finishing` bleiben laufender und pausierter Crawl bedienbar", async () => {
  await mount("de");
  send({ finishing: undefined });
  await advance(3000);
  expect(phase()).toBe("Läuft");
  expect(locked(pause("de"))).toBe(false);
  expect(locked(stop("de"))).toBe(false);
  send({ phase: "paused", finishing: false, etaS: null });
  await advance(3000);
  expect(phase()).toBe("Pausiert");
  expect(locked(screen.getByRole("button", { name: TEXT.de.resume }))).toBe(false);
  expect(locked(stop("de"))).toBe(false);
});
