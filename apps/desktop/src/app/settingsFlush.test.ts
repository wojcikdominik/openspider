// Nacharbeit fix-e2e-races (UI-125, Nachtrag 29.11.2026): Das Einstellungsfenster meldet der Hülle „bereit“ erst,
// nachdem sein Listener steht; scheitert die Registrierung, wird das protokolliert statt verschluckt.
import { beforeEach, expect, it, vi } from "vitest";

const calls: string[] = [];
const event = vi.hoisted(() => ({
  listen: vi.fn(),
  emit: vi.fn(),
}));
const log = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/event", () => event);
vi.mock("../ipc/diag", () => ({ diag: { logFrontend: log } }));

import { bindSettingsFlush, FLUSH_SETTINGS_EVENT, SETTINGS_FLUSH_READY_EVENT } from "./settingsFlush";

beforeEach(() => {
  calls.length = 0;
  event.listen.mockReset();
  event.emit.mockReset();
  log.mockReset();
  log.mockResolvedValue(undefined);
  event.emit.mockImplementation(async (name: string) => { calls.push(`emit ${name}`); });
});

// spec: UI-125
it("reports ready only after the flush listener is registered", async () => {
  let registered!: (off: () => void) => void;
  event.listen.mockImplementation((name: string) => {
    calls.push(`listen ${name}`);
    return new Promise((resolve) => { registered = resolve; });
  });
  const binding = bindSettingsFlush();
  await vi.waitFor(() => expect(event.listen).toHaveBeenCalled());
  expect(calls).toEqual([`listen ${FLUSH_SETTINGS_EVENT}`]);
  const off = vi.fn();
  registered(off);
  expect(await binding).toBe(off);
  expect(calls).toEqual([`listen ${FLUSH_SETTINGS_EVENT}`, `emit ${SETTINGS_FLUSH_READY_EVENT}`]);
  expect(log).not.toHaveBeenCalled();
});

// spec: UI-125
it("a failed registration sends no ready signal and is written to the diagnostic log", async () => {
  event.listen.mockRejectedValue(new Error("event.listen not allowed"));
  expect(await bindSettingsFlush()).toBeNull();
  expect(event.emit).not.toHaveBeenCalled();
  expect(log).toHaveBeenCalledTimes(1);
  expect(log.mock.calls[0]![0]).toMatchObject({ level: "error", message: expect.stringContaining("event.listen not allowed") });
});

// spec: UI-125
it("a failed ready signal removes the listener again and is logged", async () => {
  const off = vi.fn();
  event.listen.mockResolvedValue(off);
  event.emit.mockRejectedValue(new Error("emit failed"));
  expect(await bindSettingsFlush()).toBeNull();
  expect(off).toHaveBeenCalledTimes(1);
  expect(log.mock.calls[0]![0]).toMatchObject({ level: "error", message: expect.stringContaining("emit failed") });
});
