// fix-e2e-races (Aufgabe C): Eine bestätigte Einstellungsänderung geht nicht verloren, wenn das Fenster mitten im
// Schreiben verschwindet (Reload, Navigation, Schließen). Schreibvorgänge eines Fensters laufen nacheinander
// (`patchTail`); ein zweiter Patch wartet auf die Antwort des ersten und wäre ohne Vorkehrung nie gesendet worden.
import { afterEach, expect, it } from "vitest";
import { createClient, setClient } from "../ipc/client";
import { MockCore } from "../ipc/transport/mock";
import { bindPrefsUnload, flushPrefs, usePrefs } from "./prefs";

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((ok) => { resolve = ok; });
  return { promise, resolve };
}

/** Kern mit verzögertem erstem `settings.set` (z. B. langsame Platte); spätere Aufrufe antworten sofort. */
function slowCore() {
  const core = new MockCore();
  const gate = deferred();
  let call = 0;
  core.handlers.set("settings.set", async (args) => {
    const first = call++ === 0;
    if (first) await gate.promise;
    const patch = (args as { patch: { aiApp?: { previewEnabled?: boolean } } }).patch;
    if (patch.aiApp?.previewEnabled !== undefined) core.settings = { ...core.settings, aiApp: { ...core.settings.aiApp, previewEnabled: patch.aiApp.previewEnabled } };
    return structuredClone(core.settings);
  });
  setClient(createClient(core.transport("settings")));
  const sets = () => core.calls.filter((c) => c.cmd === "settings.set").map((c) => (c.args as { patch: unknown }).patch);
  return { core, gate, sets };
}

const flush = () => new Promise((r) => setTimeout(r, 0));

afterEach(() => setClient(null));

// spec: UI-125
// spec: OUT-222
it("shows the loss path: a second patch waits for the first answer and is not sent while that write runs", async () => {
  const { gate, sets } = slowCore();
  await usePrefs.getState().load();
  const first = usePrefs.getState().patch({ appearance: { theme: "dark" } });
  const second = usePrefs.getState().patch({ aiApp: { previewEnabled: true } });
  await flush();
  // The switch already shows "on" (optimistic), but the core has only seen the first write.
  expect(usePrefs.getState().dto?.aiApp?.previewEnabled).toBe(true);
  expect(sets()).toEqual([{ appearance: { theme: "dark" } }]);
  // Without an unload hook a window closed now would take the second write with it. (Here the window lives on.)
  gate.resolve();
  await Promise.all([first, second]);
  expect(sets()).toEqual([{ appearance: { theme: "dark" } }, { aiApp: { previewEnabled: true } }]);
});

// spec: UI-125
// spec: OUT-222
it("pagehide sends the queued patches at once, so the core gets the value although the first write is still running", async () => {
  const { core, gate, sets } = slowCore();
  const off = bindPrefsUnload(window);
  try {
    await usePrefs.getState().load();
    const first = usePrefs.getState().patch({ appearance: { theme: "light" } });
    const second = usePrefs.getState().patch({ aiApp: { previewEnabled: false } });
    const third = usePrefs.getState().patch({ aiApp: { previewEnabled: true }, appearance: { accent: null } });
    await flush();
    expect(sets()).toHaveLength(1);
    window.dispatchEvent(new Event("pagehide"));
    // Sent synchronously in pagehide, composed in order (later wins, `null` = remove is kept), after the running write.
    expect(sets()).toEqual([{ appearance: { theme: "light" } }, { aiApp: { previewEnabled: true }, appearance: { accent: null } }]);
    await flush();
    expect(core.settings.aiApp?.previewEnabled).toBe(true);
    // A page kept alive (back/forward cache) finishes normally and sends nothing twice.
    gate.resolve();
    await Promise.all([first, second, third]);
    expect(sets()).toHaveLength(2);
    expect(usePrefs.getState().dto?.aiApp?.previewEnabled).toBe(true);
  } finally { off(); }
});

// spec: UI-125
// spec: OUT-222
it("pagehide right after a single toggle still hands the write to the core", async () => {
  const { gate, sets } = slowCore();
  const off = bindPrefsUnload(window);
  try {
    await usePrefs.getState().load();
    const toggle = usePrefs.getState().patch({ aiApp: { previewEnabled: true } });
    // Same task as the click: the queued microtask has not run yet; pagehide sends the write itself.
    window.dispatchEvent(new Event("pagehide"));
    expect(sets()).toEqual([{ aiApp: { previewEnabled: true } }]);
    gate.resolve();
    await toggle;
    expect(sets()).toHaveLength(1);
  } finally { off(); }
});

// spec: UI-125
// spec: OUT-222
it("flushPrefs (native close of the settings window) resolves only after every own write is answered, in order", async () => {
  const { gate, sets } = slowCore();
  await usePrefs.getState().load();
  void usePrefs.getState().patch({ appearance: { theme: "dark" } });
  void usePrefs.getState().patch({ aiApp: { previewEnabled: false } });
  let flushed = false;
  const flushing = flushPrefs().then(() => { flushed = true; });
  await flush();
  expect(flushed).toBe(false);
  expect(sets()).toHaveLength(1);
  gate.resolve();
  await flushing;
  expect(sets()).toEqual([{ appearance: { theme: "dark" } }, { aiApp: { previewEnabled: false } }]);
});
