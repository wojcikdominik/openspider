// Unabhängige Abnahme fix-e2e-races (Produktteil), nur aus der Spec geschrieben:
// 05 UI-125 „Nachtrag 29.11.2026 – bestätigte Einstellung geht nicht verloren“ und 06 OUT-222 (App-Einstellungen).
//
// Prüfebene: das Fenster wird über `bootWindow` gestartet (wie `settings-entry.tsx`), der Kern ist ein gesteuerter
// Test-Kern, dessen `settings.set` erst antwortet, wenn der Test es sagt. „Der Kern erhält“ heißt: der Aufruf ist beim
// Kern angekommen (er wendet den JSON-Merge-Patch nach RFC 7396 beim Empfang an, die Antwort kann hängen). Das
// Verlassen der Seite ist `pagehide`; danach zählt nur, was der Kern bis zum nächsten Takt erhalten hat – im echten
// Fenster läuft danach kein Code mehr. Die Hülle (Tauri) wird über einen Mock von `@tauri-apps/api/event` simuliert.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { bootWindow, type Runtime } from "../app/runtime";
import { bindDetailPersistence } from "../features/detail/frame/persistence";
import { SettingsFrame } from "../features/settings/frame/SettingsFrame";
import { MockCore } from "../ipc/transport/mock";
import type { Transport, UiEvent } from "../ipc/transport/types";
import { usePrefs } from "./prefs";

const shell = vi.hoisted(() => ({
  handlers: new Map<string, (event: { payload: string }) => void>(),
  emitted: [] as [string, unknown][],
  /** Zweite Runde: `listen` schlägt fehl (z. B. fehlende Berechtigung). */
  failListen: false,
  /** Zweite Runde: stand der Listener für `os:flush-settings`, als „bereit“ gesendet wurde? */
  readyWhileListening: [] as boolean[],
}));

vi.mock("@tauri-apps/api/event", async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  listen: vi.fn(async (name: string, handler: (event: { payload: string }) => void) => {
    if (shell.failListen) throw new Error("event.listen not allowed");
    shell.handlers.set(name, handler);
    return () => {
      if (shell.handlers.get(name) === handler) shell.handlers.delete(name);
    };
  }),
  emit: vi.fn(async (name: string, payload: unknown) => {
    if (name === "os:settings-flush-ready") shell.readyWhileListening.push(shell.handlers.has("os:flush-settings"));
    shell.emitted.push([name, payload]);
  }),
}));

type Json = Record<string, unknown>;
const isObj = (v: unknown): v is Json => typeof v === "object" && v !== null && !Array.isArray(v);

/** RFC 7396 (JSON Merge Patch), unabhängig vom Produktcode. */
function mergePatch(target: unknown, patch: unknown): unknown {
  if (!isObj(patch)) return structuredClone(patch);
  const out: Json = isObj(target) ? structuredClone(target) : {};
  for (const [k, v] of Object.entries(patch)) {
    if (v === null) delete out[k];
    else out[k] = mergePatch(out[k], v);
  }
  return out;
}

interface Call {
  patch: Json;
  failed: boolean;
  snapshot: Json;
  answered: boolean;
  resolve: (dto: Json) => void;
  reject: (e: unknown) => void;
}

/** Gesteuerter Kern: zeichnet jedes `settings.set` auf und antwortet erst auf `answer(i)` (oder sofort mit `auto`). */
class TestCore {
  state: Json;
  calls: Call[] = [];
  /** Alle übrigen Kommandos mit Argumenten (zweite Runde: Diagnose-Log). */
  commands: [string, unknown][] = [];
  auto = false;
  rejectWhen: (patch: Json) => boolean = () => false;
  private readonly inner = new MockCore();
  constructor(initial: Json) {
    this.state = structuredClone(initial);
  }
  get received(): Json[] {
    return this.calls.map((c) => c.patch);
  }
  transport(name: Transport["name"] = "tauri"): Transport {
    const innerT = this.inner.transport("settings");
    return {
      name,
      invoke: <T,>(cmd: string, args: unknown, signal?: AbortSignal): Promise<T> => {
        if (cmd === "settings.get") return Promise.resolve(structuredClone(this.state) as T);
        if (cmd === "settings.set") return this.set((args as { patch: Json }).patch) as Promise<T>;
        this.commands.push([cmd, args]);
        return innerT.invoke<T>(cmd, args, signal);
      },
      subscribe: (window: string, onEvent: (e: UiEvent) => void) => innerT.subscribe(window, onEvent),
    };
  }
  private set(patch: Json): Promise<Json> {
    const failed = this.rejectWhen(patch);
    if (!failed) this.state = mergePatch(this.state, patch) as Json;
    let resolve!: (dto: Json) => void;
    let reject!: (e: unknown) => void;
    const p = new Promise<Json>((res, rej) => { resolve = res; reject = rej; });
    const call: Call = { patch: structuredClone(patch), failed, snapshot: structuredClone(this.state), answered: false, resolve, reject };
    this.calls.push(call);
    if (this.auto) this.answer(this.calls.length - 1);
    return p;
  }
  answer(i: number): void {
    const c = this.calls[i];
    if (!c || c.answered) return;
    c.answered = true;
    if (c.failed) c.reject({ code: "Io", message: "settings.toml nicht beschreibbar" });
    else c.resolve(structuredClone(c.snapshot));
  }
  answerAll(): void {
    this.auto = true;
    this.calls.forEach((_, i) => this.answer(i));
  }
}

const tick = () => new Promise<void>((r) => setTimeout(r, 0));
async function settle(n = 6) {
  for (let i = 0; i < n; i++) await tick();
}

async function initialSettings(): Promise<Json> {
  const base = (await new MockCore().transport("x").invoke<Json>("settings.get", {}, undefined)) as Json;
  return mergePatch(base, {
    general: { language: "en", notifications: true },
    appearance: { theme: "light", zoomPct: 100, zebra: true, rowDensity: "normal" },
    updates: { check: true, lastCheck: null, skippedVersion: "1.0.2", channel: "beta" },
  }) as Json;
}

const open: { rt: Runtime; core: TestCore }[] = [];

async function boot(transportName: Transport["name"] = "tauri") {
  const core = new TestCore(await initialSettings());
  const rt = bootWindow({ kind: "settings", transport: core.transport(transportName), menu: false, shortcuts: false });
  await rt.ready;
  await usePrefs.getState().load();
  open.push({ rt, core });
  return { core, rt };
}

/** Bedienung im Fenster: der Wert ist sofort sichtbar, das Schreiben läuft im Hintergrund. */
function change(patch: Json): Promise<void> {
  return usePrefs.getState().patch(patch);
}

/** Erwarteter Kernstand: alle Änderungen in Bedienreihenfolge auf den Ausgangsstand angewendet. */
async function expected(...patches: Json[]): Promise<Json> {
  return patches.reduce<Json>((s, p) => mergePatch(s, p) as Json, await initialSettings());
}

function leavePage() {
  window.dispatchEvent(new Event("pagehide"));
}

afterEach(async () => {
  cleanup();
  for (const { core } of open) core.answerAll();
  await settle();
  for (const { rt } of open.splice(0)) rt.dispose();
  shell.handlers.clear();
  shell.emitted.length = 0;
  shell.failListen = false;
  shell.readyWhileListening.length = 0;
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
});

describe("UI-125 Nachtrag 29.11.: Verlassen/Neuladen mit wartender Änderung", () => {
  // spec: UI-125
  // spec: OUT-222
  it("A1: zwei Änderungen, das Schreiben der ersten hängt, pagehide → der Kern hat beide", async () => {
    const { core } = await boot();
    const a = { appearance: { theme: "dark" } };
    const b = { appearance: { zoomPct: 125 } };
    void change(a);
    await settle();
    expect(core.received).toHaveLength(1);
    void change(b);
    expect(usePrefs.getState().appearance.zoomPct).toBe(125); // Steuerelement zeigt den neuen Wert
    leavePage();
    await settle();
    expect(core.state).toEqual(await expected(a, b));
  });

  // spec: UI-125
  // spec: OUT-222
  it("A2: drei Änderungen hinter einer hängenden → der Kern hat alle drei", async () => {
    const { core } = await boot();
    const a = { appearance: { theme: "dark" } };
    const b = { appearance: { zoomPct: 125 } };
    const c = { updates: { channel: "stable" } };
    void change(a);
    await settle();
    void change(b);
    void change(c);
    leavePage();
    await settle();
    expect(core.state).toEqual(await expected(a, b, c));
  });

  // spec: UI-125
  it("A3: derselbe Schlüssel zweimal hinter der hängenden Änderung → der zuletzt gewählte Wert gilt im Kern", async () => {
    const { core } = await boot();
    const a = { appearance: { theme: "dark" } };
    void change(a);
    await settle();
    void change({ appearance: { zoomPct: 110 } });
    void change({ appearance: { zoomPct: 125 } });
    leavePage();
    await settle();
    expect((core.state.appearance as Json).zoomPct).toBe(125);
    expect(core.state).toEqual(await expected(a, { appearance: { zoomPct: 125 } }));
  });

  // spec: UI-125
  it("A4: hängende und wartende Änderung betreffen denselben Schlüssel → der zuletzt gewählte Wert gilt im Kern", async () => {
    const { core } = await boot();
    void change({ appearance: { zoomPct: 110 } });
    await settle();
    void change({ appearance: { zoomPct: 125 } });
    leavePage();
    await settle();
    expect((core.state.appearance as Json).zoomPct).toBe(125);
  });

  // spec: UI-125
  // spec: OUT-222
  it("A5: Entfernen eines Werts (null) bleibt erhalten, auch wenn danach ein Geschwisterschlüssel geändert wird", async () => {
    const { core } = await boot();
    const a = { appearance: { theme: "dark" } };
    const b = { updates: { skippedVersion: null } };
    const c = { updates: { channel: "stable" } };
    void change(a);
    await settle();
    void change(b);
    void change(c);
    leavePage();
    await settle();
    const updates = core.state.updates as Json;
    expect("skippedVersion" in updates).toBe(false);
    expect(updates.channel).toBe("stable");
    expect(core.state).toEqual(await expected(a, b, c));
  });

  // spec: UI-125
  // spec: OUT-222
  it("A6: erst gesetzt, dann entfernt (null) → im Kern ist der Wert entfernt", async () => {
    const { core } = await boot();
    void change({ appearance: { theme: "dark" } });
    await settle();
    void change({ updates: { skippedVersion: "1.0.3" } });
    void change({ updates: { skippedVersion: null } });
    leavePage();
    await settle();
    expect("skippedVersion" in (core.state.updates as Json)).toBe(false);
  });

  // spec: UI-125
  it("A7: verschachtelte Schlüssel desselben Abschnitts überschreiben sich nicht gegenseitig", async () => {
    const { core } = await boot();
    const a = { appearance: { theme: "dark" } };
    const b = { appearance: { zoomPct: 125 } };
    const c = { appearance: { zebra: false } };
    void change(a);
    await settle();
    void change(b);
    void change(c);
    leavePage();
    await settle();
    const ap = core.state.appearance as Json;
    expect([ap.theme, ap.zoomPct, ap.zebra, ap.rowDensity]).toEqual(["dark", 125, false, "normal"]);
    expect(core.state).toEqual(await expected(a, b, c));
  });
});

describe("UI-125 Nachtrag 29.11.: kein doppeltes Senden", () => {
  // spec: UI-125
  it("B1: die hängende erste Antwort kommt nach dem Verlassen doch noch → es wird nichts ein zweites Mal gesendet", async () => {
    const { core } = await boot();
    const a = { appearance: { theme: "dark" } };
    const b = { appearance: { zoomPct: 125 } };
    const c = { appearance: { zebra: false } };
    void change(a);
    await settle();
    void change(b);
    void change(c);
    leavePage();
    await settle();
    // Vorbedingung (wie A2): beim Verlassen ist alles beim Kern.
    expect(core.state).toEqual(await expected(a, b, c));
    const atLeave = core.calls.length;
    core.answerAll();
    await settle(12);
    expect(core.calls).toHaveLength(atLeave);
    expect(core.state).toEqual(await expected(a, b, c));
    expect(usePrefs.getState().appearance).toMatchObject({ theme: "dark", zoomPct: 125, zebra: false });
  });

  // spec: UI-125
  it("B2: ohne wartende Änderung sendet das Verlassen nichts (Regressionswächter)", async () => {
    const { core } = await boot();
    core.auto = true;
    await change({ appearance: { theme: "dark" } });
    await settle();
    expect(core.calls).toHaveLength(1);
    leavePage();
    await settle();
    expect(core.calls).toHaveLength(1);
  });

  // spec: UI-125
  it("B3: nur die bereits gesendete Änderung hängt → das Verlassen sendet sie nicht noch einmal (Regressionswächter)", async () => {
    const { core } = await boot();
    void change({ appearance: { theme: "dark" } });
    await settle();
    leavePage();
    await settle();
    core.answerAll();
    await settle();
    expect(core.calls).toHaveLength(1);
  });
});

describe("UI-125 Nachtrag 29.11.: kontrolliertes Schließen des Einstellungsfensters", () => {
  async function bootWithShell() {
    const booted = await boot("tauri");
    await waitFor(() => expect(shell.handlers.has("os:flush-settings")).toBe(true), { timeout: 2000 });
    return booted;
  }
  const askToClose = (reply: string) => shell.handlers.get("os:flush-settings")!({ payload: reply });
  const replies = (reply: string) => shell.emitted.filter(([name]) => name === reply);

  // spec: UI-125
  // spec: OUT-222
  it("C1: „fertig“ erst, wenn alle eigenen Schreibvorgänge vom Kern beantwortet sind", async () => {
    const { core } = await bootWithShell();
    const a = { appearance: { theme: "dark" } };
    const b = { appearance: { zoomPct: 125 } };
    void change(a);
    await settle();
    void change(b);
    askToClose("reply-c1");
    await settle();
    expect(replies("reply-c1")).toHaveLength(0);
    core.answer(0);
    await settle();
    expect(replies("reply-c1")).toHaveLength(0); // b ist gesendet oder wartet, aber noch nicht beantwortet
    core.answerAll();
    await settle();
    expect(replies("reply-c1")).toHaveLength(1);
    expect(core.state).toEqual(await expected(a, b));
  });

  // spec: UI-125
  it("C2: ein abgelehnter Schreibvorgang blockiert das Schließen nicht auf Dauer", async () => {
    const { core } = await bootWithShell();
    core.rejectWhen = (p) => isObj(p.appearance) && "theme" in p.appearance;
    void change({ appearance: { theme: "dark" } });
    await settle();
    void change({ appearance: { zoomPct: 125 } });
    askToClose("reply-c2");
    core.answer(0); // abgelehnt
    await settle();
    core.answerAll();
    await settle();
    expect(replies("reply-c2")).toHaveLength(1);
    expect((core.state.appearance as Json).zoomPct).toBe(125);
  });

  // spec: UI-125
  it("C3: lehnt der Kern alle ab, kommt das Signal trotzdem", async () => {
    const { core } = await bootWithShell();
    core.rejectWhen = () => true;
    void change({ appearance: { theme: "dark" } });
    await settle();
    void change({ appearance: { zoomPct: 125 } });
    askToClose("reply-c3");
    core.answerAll();
    await settle();
    expect(replies("reply-c3")).toHaveLength(1);
  });

  // spec: UI-125
  it("C4: ohne wartende Änderung kommt das Signal sofort, ohne den Kern zu fragen", async () => {
    const { core } = await bootWithShell();
    const before = core.calls.length;
    askToClose("reply-c4");
    await settle(2);
    expect(replies("reply-c4")).toHaveLength(1);
    expect(core.calls).toHaveLength(before);
  });

  // spec: UI-125
  it("C5: Beenden der App – eine wartende Änderung des Hauptfensters (Zoom) ist vor dem „fertig“ an die Hülle beim Kern beantwortet", async () => {
    const { core } = await boot("mock");
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const off = await bindDetailPersistence();
    try {
      expect(shell.handlers.has("os:flush-ui-state")).toBe(true);
      void change({ appearance: { theme: "dark" } });
      await settle();
      void change({ appearance: { zoomPct: 125 } });
      shell.handlers.get("os:flush-ui-state")!({ payload: "reply-c5" });
      await settle();
      expect(replies("reply-c5")).toHaveLength(0);
      core.answerAll();
      await settle();
      expect(replies("reply-c5")).toHaveLength(1);
      expect((core.state.appearance as Json).zoomPct).toBe(125);
    } finally {
      off();
    }
  });
});

describe("UI-125/OUT-222: Ablehnung durch den Kern und Rücknahme im Steuerelement", () => {
  async function renderAppearance() {
    const booted = await boot();
    await act(async () => {
      render(<SettingsFrame anchor="appearance" />);
    });
    await waitFor(() => expect(screen.getByRole("switch", { name: "Alternating row colors" })).toBeInTheDocument());
    return booted;
  }
  const zebra = () => screen.getByRole("switch", { name: "Alternating row colors" });
  const dark = () => screen.getByRole("radio", { name: "Dark" });
  const light = () => screen.getByRole("radio", { name: "Light" });

  // spec: UI-125
  // spec: OUT-222
  it("D1: erste (hängende) Änderung wird abgelehnt, dazwischen pagehide → Steuerelement zeigt den bestätigten Wert, die zweite gilt", async () => {
    const { core } = await renderAppearance();
    core.rejectWhen = (p) => isObj(p.appearance) && "zebra" in p.appearance;
    expect(zebra()).toBeChecked();
    fireEvent.click(zebra());
    await settle();
    expect(zebra()).not.toBeChecked();
    fireEvent.click(dark());
    expect(dark()).toBeChecked();
    leavePage();
    await act(async () => {
      core.answerAll();
      await settle();
    });
    expect(zebra()).toBeChecked();
    expect(dark()).toBeChecked();
    expect((core.state.appearance as Json).zebra).toBe(true);
    expect((core.state.appearance as Json).theme).toBe("dark");
  });

  // spec: UI-125
  // spec: OUT-222
  it("D2: die zweite (beim Verlassen abgesetzte) Änderung wird abgelehnt → Steuerelement zeigt wieder den bestätigten Wert", async () => {
    const { core } = await renderAppearance();
    core.rejectWhen = (p) => isObj(p.appearance) && "theme" in p.appearance;
    fireEvent.click(zebra());
    await settle();
    fireEvent.click(dark());
    leavePage();
    await act(async () => {
      core.answerAll();
      await settle();
    });
    expect(light()).toBeChecked();
    expect(zebra()).not.toBeChecked();
    expect(core.state.appearance as Json).toMatchObject({ theme: "light", zebra: false });
  });
});

describe("Zweite Runde (59f0ee7c): Bereit-Meldung des Einstellungsfensters", () => {
  // spec: UI-125
  it("E1: das Einstellungsfenster meldet der Hülle „bereit“ erst, wenn sein Listener steht – genau einmal", async () => {
    await boot("tauri");
    await waitFor(() => expect(shell.emitted.some(([n]) => n === "os:settings-flush-ready")).toBe(true), { timeout: 2000 });
    await settle();
    expect(shell.readyWhileListening).toEqual([true]);
  });

  // spec: UI-125
  it("E2: scheitert die Registrierung, meldet das Fenster nicht „bereit“ und protokolliert den Fehler", async () => {
    shell.failListen = true;
    const { core } = await boot("tauri");
    await waitFor(() => expect(core.commands.some(([c]) => c === "diag.logFrontend")).toBe(true), { timeout: 2000 });
    const [, args] = core.commands.find(([c]) => c === "diag.logFrontend")!;
    expect((args as { level?: string }).level).toBe("error");
    expect(shell.emitted.some(([n]) => n === "os:settings-flush-ready")).toBe(false);
    // Wartende Änderungen gehen dann weiter über das Verlassen der Seite an den Kern (wie A1).
    const a = { appearance: { theme: "dark" } };
    const b = { appearance: { zoomPct: 125 } };
    void change(a);
    await settle();
    void change(b);
    leavePage();
    await settle();
    expect(core.state).toEqual(await expected(a, b));
  });

  // spec: UI-125
  it("E3: Haupt- und Viz-Fenster melden kein „bereit“ für das Einstellungsfenster", async () => {
    const core = new TestCore(await initialSettings());
    const rt = bootWindow({ kind: "main", transport: core.transport("tauri"), menu: false, shortcuts: false });
    open.push({ rt, core });
    await rt.ready;
    await settle();
    expect(shell.emitted.some(([n]) => n === "os:settings-flush-ready")).toBe(false);
    expect(shell.handlers.has("os:flush-settings")).toBe(false);
  });
});
