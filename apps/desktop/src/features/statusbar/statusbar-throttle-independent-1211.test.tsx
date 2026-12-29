// acceptance: independent
// Unabhängige Abnahme zum Nachtrag 11.12.2026 zu CRAWL-146 „Anzeige der Drosselung“ (Vitest, jsdom).
// Erwartungen allein aus der Spec (docs/spec/01-crawl.md CRAWL-097, CRAWL-145 Nachtrag 11.11.2026, CRAWL-146;
// docs/spec/05-ui.md UI-013):
// - Die Drosselung eines Hosts öffnet keinen Dialog.
// - Solange mindestens ein Host gedrosselt ist, zeigt die Statusleiste den Hinweis „Gedrosselt“ („Throttled“).
// - Sein Tooltip nennt die betroffenen Hosts und erklärt in einem Satz: Der Server hat Anfragen abgewiesen oder um
//   Wartezeit gebeten (Statuscode 429 oder 503); OpenSpider wartet deshalb zwischen den Anfragen an diesen Host und
//   wird von selbst wieder schneller, sobald der Host normal antwortet.
// - Beginn und Ende kommen je Host als Notice im Tick: `crawl-throttled` / `crawl-throttle-cleared` mit Argument `host`.
// - Der Hinweis zum begrenzten Crawl-delay (CRAWL-145, Nachtrag 11.11.2026) bleibt unverändert.
// Fixture: laufender Crawl aus `header/fixtures/tick-running.json`; Meldungen kommen wie im Betrieb über den Tick.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Statusbar } from "./Statusbar";
import { Notifications } from "../notifications/Notifications";
import { setupHeader, tick } from "../header/fixtures/setup";
import { attachSession, useSession } from "../../state/session";
import { createEventBus } from "../../ipc/events";
import { setLanguage } from "../../i18n";
import type { Notice } from "../../ipc/gen/Notice";

let seq = 0;
beforeEach(async () => { setupHeader(); seq = tick.seq - 1; await setLanguage("en"); vi.useFakeTimers(); });
afterEach(() => { cleanup(); vi.useRealTimers(); });

const throttled = (host: string, level: Notice["level"] = "warning"): Notice => ({ level, code: "crawl-throttled", args: { host } });
const cleared = (host: string, level: Notice["level"] = "info"): Notice => ({ level, code: "crawl-throttle-cleared", args: { host } });
const delay = (origin: string, seconds: number, applied: boolean): Notice => ({
  level: "info", code: "crawl-delay",
  args: { origin, seconds, applied, effectiveSeconds: applied ? Math.min(60, seconds) : 0, capped: applied && seconds > 60 },
});

/** Ein Tick des laufenden Crawls (Fixture) mit den gegebenen Meldungen; danach ist die Statusleiste gezeichnet. */
function sendTick(notices: Notice[]) {
  act(() => {
    useSession.getState().applyTick({ ...tick, seq: ++seq, notices });
    vi.advanceTimersByTime(1000);
  });
}

function mount(withNotifications = true) {
  const bus = createEventBus();
  const off = attachSession(bus);
  const view = render(<>{withNotifications && <Notifications />}<Statusbar /></>);
  sendTick([]);
  return { ...view, bus, off };
}

const LABEL = { en: "Throttled", de: "Gedrosselt" } as const;
type Lang = keyof typeof LABEL;

function statusBar(): HTMLElement {
  return screen.getByTestId("crawl-status");
}
/** Innerste Elemente der Statusleiste, deren Text genau der Hinweis „Gedrosselt“/„Throttled“ ist. */
function hints(lang: Lang = "en"): HTMLElement[] {
  const label = LABEL[lang];
  const all = [...statusBar().querySelectorAll<HTMLElement>("*")].filter(el => el.textContent?.trim() === label);
  return all.filter(el => ![...el.children].some(child => child.textContent?.trim() === label));
}
function onlyHint(lang: Lang = "en"): HTMLElement {
  const found = hints(lang);
  expect(found).toHaveLength(1);
  return found[0]!;
}
/** Das fokussierbare Element des Hinweises: er selbst oder ein Vorfahr, der nichts anderes als den Hinweis zeigt. */
function focusTarget(el: HTMLElement, lang: Lang = "en"): HTMLElement | null {
  for (let node: HTMLElement | null = el; node && node !== statusBar(); node = node.parentElement) {
    if (node.textContent?.trim() !== LABEL[lang] && node !== el) break;
    if (node.tabIndex >= 0 && !node.hasAttribute("disabled")) return node;
  }
  return null;
}
const textOf = (ids: string | null) => (ids ?? "").split(/\s+/).filter(Boolean).map(id => document.getElementById(id)?.textContent ?? "").join(" ");
/** Was Hilfstechnik zum Hinweis erfährt: Name und Beschreibung (aria-label/-labelledby, aria-describedby, title). */
function accessibleText(el: HTMLElement): string {
  const parts: string[] = [];
  for (let node: HTMLElement | null = el; node && node !== statusBar(); node = node.parentElement) {
    if (node !== el && node.textContent?.trim() !== el.textContent?.trim()) break;
    parts.push(node.getAttribute("aria-label") ?? "", textOf(node.getAttribute("aria-labelledby")), textOf(node.getAttribute("aria-describedby")), node.getAttribute("title") ?? "");
  }
  return parts.filter(Boolean).join(" ");
}
/** Öffnet den Tooltip per Tastatur (Tab-Modalität, dann Fokus) und liefert seinen Text. */
function tooltipByKeyboard(lang: Lang = "en"): string {
  const target = focusTarget(onlyHint(lang), lang);
  expect(target, "der Hinweis muss per Tastatur fokussierbar sein").not.toBeNull();
  act(() => {
    fireEvent.keyDown(document.body, { key: "Tab", code: "Tab" });
    fireEvent.keyUp(document.body, { key: "Tab", code: "Tab" });
    target!.focus();
    vi.advanceTimersByTime(1000);
  });
  expect(document.activeElement).toBe(target);
  const tip = screen.getByRole("tooltip");
  const text = tip.textContent ?? "";
  act(() => { target!.blur(); fireEvent.keyDown(document.body, { key: "Escape" }); vi.advanceTimersByTime(1000); });
  return text;
}
const occurrences = (text: string, host: string) =>
  (text.match(new RegExp(`(^|[^\\w.-])${host.replace(/[.]/g, "\\.")}(?![\\w.-])`, "g")) ?? []).length;

/** Die Erklärung aus der Spec, in einem einzigen Satz des Tooltips. */
function expectExplanation(text: string, lang: Lang) {
  const sentences = text.split(/(?<=[.!?])\s+/);
  const parts = lang === "de"
    ? [/abgewiesen/, /Wartezeit/, /429/, /503/, /OpenSpider/, /wartet/, /zwischen den Anfragen/, /schneller/, /normal antwortet|normal antworten/]
    : [/reject|refus|declin/i, /wait|pause|delay/i, /429/, /503/, /OpenSpider/, /between/i, /faster|speed/i, /normal/i];
  expect(sentences.some(s => parts.every(p => p.test(s))), `ein Satz mit der ganzen Erklärung: ${text}`).toBe(true);
  if (lang === "en") expect(text).not.toMatch(/abgewiesen|Wartezeit|Gedrosselt/);
}

// spec: CRAWL-146
// spec: UI-013
// spec: CRAWL-097
it.each(["en", "de"] as const)("Fixture tick-running (%s): 429 ohne Retry-After → Hinweis in der Statusleiste, Tooltip mit Host und Erklärsatz, kein Dialog", async (lang) => {
  await act(async () => { await setLanguage(lang); });
  mount();
  expect(hints(lang)).toHaveLength(0);
  sendTick([throttled("slow.test")]);
  onlyHint(lang);
  const tip = tooltipByKeyboard(lang);
  expect(occurrences(tip, "slow.test")).toBe(1);
  expectExplanation(tip, lang);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(document.body.textContent).not.toMatch(/Crawl-Meldung|Crawl notice/);
  expect(document.body.textContent).not.toContain("crawl-throttled");
});

// spec: CRAWL-146
it.each(["warning", "error", "info"] as const)("eine Drosselung (Notice-Stufe %s) öffnet keinen Dialog, auch nicht beim Ende", (level) => {
  const { bus } = mount();
  sendTick([throttled("slow.test", level)]);
  expect(screen.queryByRole("dialog")).toBeNull();
  act(() => { bus.emit({ kind: "notice", notice: throttled("other.test", level) }); vi.advanceTimersByTime(1000); });
  expect(screen.queryByRole("dialog")).toBeNull();
  sendTick([cleared("slow.test", level), cleared("other.test", level)]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.body.textContent).not.toContain("crawl-throttle");
});

// spec: CRAWL-146
// spec: UI-013
it.each(["en", "de"] as const)("Hilfstechnik (%s): der Hinweis ist fokussierbar, Name/Beschreibung nennen Host und Erklärung", async (lang) => {
  await act(async () => { await setLanguage(lang); });
  mount();
  sendTick([throttled("slow.test")]);
  const target = focusTarget(onlyHint(lang), lang);
  expect(target).not.toBeNull();
  expect(target!.tabIndex).toBeGreaterThanOrEqual(0);
  const text = accessibleText(target!);
  expect(text).toContain(LABEL[lang]);
  expect(occurrences(text, "slow.test")).toBeGreaterThanOrEqual(1);
  expectExplanation(text, lang);
});

// spec: CRAWL-146
it("Ende der Drosselung des einzigen Hosts → der Hinweis verschwindet", () => {
  mount();
  sendTick([throttled("slow.test")]);
  onlyHint();
  sendTick([cleared("slow.test")]);
  expect(hints()).toHaveLength(0);
});

// spec: CRAWL-146
// spec: UI-013
it.each(["en", "de"] as const)("zwei Hosts (%s): Tooltip nennt beide; endet einer, bleibt der Hinweis für den anderen", async (lang) => {
  await act(async () => { await setLanguage(lang); });
  mount();
  sendTick([throttled("alpha.test"), throttled("beta.test")]);
  let tip = tooltipByKeyboard(lang);
  expect(occurrences(tip, "alpha.test")).toBe(1);
  expect(occurrences(tip, "beta.test")).toBe(1);
  sendTick([cleared("alpha.test")]);
  onlyHint(lang);
  tip = tooltipByKeyboard(lang);
  expect(occurrences(tip, "alpha.test")).toBe(0);
  expect(occurrences(tip, "beta.test")).toBe(1);
  expectExplanation(tip, lang);
  sendTick([cleared("beta.test")]);
  expect(hints(lang)).toHaveLength(0);
});

// spec: CRAWL-146
it("zwei Hosts in getrennten Ticks: der zweite kommt zum Tooltip hinzu, es bleibt ein Hinweis", () => {
  mount();
  sendTick([throttled("alpha.test")]);
  sendTick([throttled("beta.test")]);
  const tip = tooltipByKeyboard();
  expect(occurrences(tip, "alpha.test")).toBe(1);
  expect(occurrences(tip, "beta.test")).toBe(1);
});

// spec: CRAWL-146
it("derselbe Host zweimal gedrosselt: ein Hinweis, Host einmal im Tooltip; ein Ende genügt", () => {
  mount();
  sendTick([throttled("slow.test")]);
  sendTick([throttled("slow.test"), throttled("slow.test")]);
  const tip = tooltipByKeyboard();
  expect(occurrences(tip, "slow.test")).toBe(1);
  sendTick([cleared("slow.test")]);
  expect(hints()).toHaveLength(0);
});

// spec: CRAWL-146
it("Ende für einen nie gedrosselten Host: kein Hinweis entsteht, ein anderer gedrosselter Host bleibt", () => {
  mount();
  sendTick([cleared("never.test")]);
  expect(hints()).toHaveLength(0);
  sendTick([throttled("slow.test")]);
  sendTick([cleared("never.test")]);
  const tip = tooltipByKeyboard();
  expect(occurrences(tip, "slow.test")).toBe(1);
  expect(occurrences(tip, "never.test")).toBe(0);
});

// spec: CRAWL-146
it("Ende und erneuter Beginn: der Hinweis verschwindet und erscheint wieder", () => {
  mount();
  sendTick([throttled("slow.test")]);
  sendTick([cleared("slow.test")]);
  expect(hints()).toHaveLength(0);
  sendTick([throttled("slow.test")]);
  expect(occurrences(tooltipByKeyboard(), "slow.test")).toBe(1);
});

// spec: CRAWL-146
it("Beginn und Ende im selben Tick: danach ist kein Host gedrosselt", () => {
  mount();
  sendTick([throttled("slow.test"), cleared("slow.test")]);
  expect(hints()).toHaveLength(0);
});

/** Sichtbare Crawl-delay-Hinweise mit Tooltip (title oder aria-describedby). */
function delayHints(): { text: string; tip: string }[] {
  const all = [...statusBar().querySelectorAll<HTMLElement>("*")].filter(el => /Crawl-delay/.test(el.textContent ?? ""));
  return all.filter(el => ![...el.children].some(child => /Crawl-delay/.test(child.textContent ?? "")))
    .map(el => ({ text: el.textContent ?? "", tip: el.getAttribute("title") ?? textOf(el.getAttribute("aria-describedby")) }))
    .sort((a, b) => a.text.localeCompare(b.text));
}

// spec: CRAWL-146
// spec: CRAWL-145
it.each(["en", "de"] as const)("Crawl-delay-Hinweise (%s, begrenzt/angewandt/nicht angewandt) bleiben mit gedrosselten Hosts unverändert", async (lang) => {
  await act(async () => { await setLanguage(lang); });
  const delays = [delay("https://alpha.test", 120, true), delay("http://alpha.test", 120, true), delay("https://beta.test", 120, true), delay("https://gamma.test", 3, false)];
  mount();
  sendTick(delays);
  const before = delayHints();
  expect(before).toHaveLength(2);
  cleanup();
  setupHeader(); seq = tick.seq - 1;
  mount();
  sendTick([...delays, throttled("alpha.test"), throttled("delta.test")]);
  expect(delayHints()).toEqual(before);
  onlyHint(lang);
  sendTick([cleared("alpha.test"), cleared("delta.test")]);
  expect(delayHints()).toEqual(before);
  expect(hints(lang)).toHaveLength(0);
});
