// App-Einstellungen im Frontend (Gerüst): spiegelt `settings.toml` (OUT-222) über settings.get/settings.set, validiert mit
// zod und hält die aufgelösten Werte für Erscheinungsbild und Sprache (UI-120, UI-121).
import { create } from "zustand";
import { z } from "zod";
import { resolveLanguage } from "../i18n";
import { toCmdError, type CmdError } from "../ipc/errors";
import type { AppSettingsDto } from "../ipc/gen/AppSettingsDto";
import { settings as settingsApi } from "../ipc/settings";
import { isHexColor } from "../ui/tokens/color";
import { DEFAULT_APPEARANCE, type AppearanceState } from "../ui/tokens/theme";
import { ZOOM_STEPS } from "../ui/tokens/tokens";

export const LIVE_INTERVAL_RANGE = { min: 250, max: 5000 } as const;

const appearanceSchema = z.object({
  theme: z.enum(["light", "dark", "system"]).catch(DEFAULT_APPEARANCE.theme),
  accent: z.string().refine(isHexColor).catch(DEFAULT_APPEARANCE.accent),
  zoomPct: z
    .number()
    .refine((n) => (ZOOM_STEPS as readonly number[]).includes(n))
    .catch(DEFAULT_APPEARANCE.zoomPct),
  rowDensity: z.enum(["compact", "normal"]).catch(DEFAULT_APPEARANCE.density),
  zebra: z.boolean().catch(DEFAULT_APPEARANCE.zebra),
  liveIntervalMs: z
    .number()
    .transform((n) => Math.min(LIVE_INTERVAL_RANGE.max, Math.max(LIVE_INTERVAL_RANGE.min, Math.round(n))))
    .catch(500),
});

export interface NormalizedPrefs {
  appearance: AppearanceState;
  liveIntervalMs: number;
  /** `system` oder eine Sprachkennung. */
  languageSetting: string;
  notifications: boolean;
}

/** Macht aus einer (möglicherweise fehlerhaften) Antwort des Kerns gültige Werte; Unlesbares fällt auf Standardwerte. */
export function normalizeSettings(dto: AppSettingsDto): NormalizedPrefs {
  const a = appearanceSchema.parse(dto.appearance ?? {});
  const language = typeof dto.general?.language === "string" && dto.general.language !== "" ? dto.general.language : "system";
  return {
    appearance: { theme: a.theme, accent: a.accent, zoomPct: a.zoomPct, density: a.rowDensity, zebra: a.zebra },
    liveIntervalMs: a.liveIntervalMs,
    languageSetting: language,
    notifications: dto.general?.notifications !== false,
  };
}

type Patch = Record<string, unknown>;

export interface PrefsState {
  loaded: boolean;
  error: CmdError | null;
  dto: AppSettingsDto | null;
  appearance: AppearanceState;
  liveIntervalMs: number;
  languageSetting: string;
  /** Aufgelöste Sprache (System → Systemsprache, sonst Englisch). */
  language: string;
  notifications: boolean;
  restartRequired: string[];
  load(): Promise<void>;
  /** JSON-Merge-Patch über `AppSettingsDto` (camelCase), z. B. `{ appearance: { theme: "dark" } }`; wirkt sofort. */
  patch(patch: Patch): Promise<void>;
  /** Setzt das Erscheinungsbild auf die Standardwerte (UI-021/125). */
  resetAppearance(): Promise<void>;
}

function fromNormalized(n: NormalizedPrefs, locales?: readonly string[]): Pick<PrefsState, "appearance" | "liveIntervalMs" | "languageSetting" | "language" | "notifications"> {
  return {
    appearance: n.appearance,
    liveIntervalMs: n.liveIntervalMs,
    languageSetting: n.languageSetting,
    language: resolveLanguage(n.languageSetting, locales),
    notifications: n.notifications,
  };
}

function mergeDeep(target: unknown, patch: unknown): unknown {
  if (typeof patch !== "object" || patch === null || Array.isArray(patch)) return patch;
  const base: Record<string, unknown> = typeof target === "object" && target !== null && !Array.isArray(target) ? { ...(target as Record<string, unknown>) } : {};
  for (const [k, v] of Object.entries(patch as Record<string, unknown>)) {
    if (v === null) delete base[k];
    else base[k] = mergeDeep(base[k], v);
  }
  return base;
}

// Reads may overlap a local edit or a settingsChanged event. Only the newest
// read from the same mutation generation may replace the visible preferences.
let readGeneration = 0;
let mutationGeneration = 0;
const pendingPatches = new Map<string, Patch>();
// getRandomValues also works on custom app origins without secure-context UUID APIs.
const sender = Array.from(globalThis.crypto.getRandomValues(new Uint32Array(4)), value => value.toString(16)).join("-");
let broadcast: BroadcastChannel | null = null;
let confirmedDto: AppSettingsDto | null = null;
let patchTail: Promise<unknown> = Promise.resolve();
// Own writes waiting behind an earlier one in `patchTail`, not yet handed to the core, and writes still in progress.
const unsent = new Map<string, Patch>();
const sentEarly = new Map<string, Promise<AppSettingsDto>>();
const writes = new Set<Promise<void>>();

/** Composes JSON merge patches in order (later wins); `null` (remove) is kept, unlike `mergeDeep`. */
function composePatch(first: Patch, next: Patch): Patch {
  const out: Patch = { ...first };
  for (const [k, v] of Object.entries(next)) {
    const prev = out[k];
    const nested = (x: unknown): x is Patch => typeof x === "object" && x !== null && !Array.isArray(x);
    out[k] = nested(v) && nested(prev) ? composePatch(prev, v) : v;
  }
  return out;
}

/**
 * UI-125/OUT-222 (fix-e2e-races): the page is leaving (reload, navigation, closed window) and cannot wait any more. Writes
 * still queued behind a running one would never be sent, so they go to the core now, composed into one patch (sent
 * after the running one on the same connection). The core finishes a received `settings.set` without the window.
 */
export function sendUnsentPrefs(): void {
  if (unsent.size === 0) return;
  const patch = [...unsent.values()].reduce(composePatch, {});
  const ids = [...unsent.keys()];
  unsent.clear();
  let write: Promise<AppSettingsDto>;
  try {
    write = settingsApi.set({ patch: patch as never });
  } catch (e) {
    write = Promise.reject(e);
  }
  write.catch(() => undefined);
  for (const id of ids) sentEarly.set(id, write);
}

/** Controlled close (native shell): resolves once every own write has been answered by the core, in order. */
export async function flushPrefs(): Promise<void> {
  while (writes.size > 0) await Promise.allSettled([...writes]);
}

/** Registers `sendUnsentPrefs` for `pagehide`; returns the unbinding. */
export function bindPrefsUnload(target: Window = window): () => void {
  target.addEventListener("pagehide", sendUnsentPrefs);
  return () => target.removeEventListener("pagehide", sendUnsentPrefs);
}

function publishPrefs() {
  const dto = [...pendingPatches.values()].reduce<AppSettingsDto | null>(
    (base, pending) => base ? mergeDeep(base, pending) as AppSettingsDto : null,
    confirmedDto,
  );
  if (dto) usePrefs.setState({ dto, restartRequired: dto.restartRequired ?? [], ...fromNormalized(normalizeSettings(dto)) });
}

// UI-120/UI-121: transport the live edit independently of disk writes and the
// settingsChanged -> settings.get round trip. Bridge instances have isolated homes.
export function startPrefsBroadcast(scope: string): () => void {
  if (typeof BroadcastChannel === "undefined") return () => undefined;
  const channel = new BroadcastChannel(`openspider-prefs:${scope}`);
  broadcast = channel;
  channel.onmessage = ({ data }: MessageEvent<{
    sender: string; id: string; patch?: Patch; dto?: AppSettingsDto; error?: CmdError | null;
  }>) => {
    if (data.sender === sender) return;
    ++readGeneration;
    if (pendingPatches.size === 0) confirmedDto = usePrefs.getState().dto;
    if (data.patch) pendingPatches.set(data.id, data.patch);
    else {
      pendingPatches.delete(data.id);
      if (data.dto) {
        confirmedDto = data.dto;
        usePrefs.setState({ loaded: true });
      }
      usePrefs.setState({ error: data.error ?? null });
    }
    publishPrefs();
  };
  return () => {
    channel.close();
    if (broadcast === channel) broadcast = null;
  };
}

export const usePrefs = create<PrefsState>((set, get) => ({
  loaded: false,
  error: null,
  dto: null,
  appearance: DEFAULT_APPEARANCE,
  liveIntervalMs: 500,
  languageSetting: "system",
  language: "en",
  notifications: true,
  restartRequired: [],

  async load() {
    const read = ++readGeneration;
    const mutation = mutationGeneration;
    try {
      const dto = await settingsApi.get();
      // A window can receive a live edit while its initial read is in flight.
      // Use that read as the baseline, then apply the pending overlay.
      if (!get().loaded && confirmedDto === null) {
        confirmedDto = dto;
        set({ loaded: true });
        publishPrefs();
        return;
      }
      if (read !== readGeneration || mutation !== mutationGeneration || pendingPatches.size > 0) return;
      confirmedDto = dto;
      set({ loaded: true, error: null, dto, restartRequired: dto.restartRequired ?? [], ...fromNormalized(normalizeSettings(dto)) });
    } catch (e) {
      if (read === readGeneration && mutation === mutationGeneration && pendingPatches.size === 0) set({ error: toCmdError(e) });
    }
  },

  async patch(patch) {
    const mutation = ++mutationGeneration;
    ++readGeneration;
    // With no writes in flight the visible DTO is the confirmed baseline.
    if (pendingPatches.size === 0) confirmedDto = get().dto;
    const id = `${sender}:${mutation}`;
    pendingPatches.set(id, patch);
    broadcast?.postMessage({ sender, id, patch });
    publishPrefs();
    let done!: () => void;
    const written = new Promise<void>((resolve) => { done = resolve; });
    writes.add(written);
    unsent.set(id, patch);
    try {
      const saving = patchTail.then(() => {
        const early = sentEarly.get(id);
        sentEarly.delete(id);
        if (early) return early;
        unsent.delete(id);
        return settingsApi.set({ patch: patch as never });
      });
      patchTail = saving.catch(() => undefined);
      const dto = await saving;
      // Even an older successful write advances the baseline for later rollbacks.
      confirmedDto = dto;
      if (mutation === mutationGeneration) set({ error: null });
    } catch (e) {
      if (mutation === mutationGeneration) set({ error: toCmdError(e) });
    } finally {
      pendingPatches.delete(id);
      broadcast?.postMessage({ sender, id, dto: confirmedDto, error: get().error });
      publishPrefs();
      writes.delete(written);
      done();
    }
  },

  async resetAppearance() {
    await get().patch({
      appearance: {
        theme: DEFAULT_APPEARANCE.theme,
        accent: DEFAULT_APPEARANCE.accent,
        zoomPct: DEFAULT_APPEARANCE.zoomPct,
        rowDensity: DEFAULT_APPEARANCE.density,
        zebra: DEFAULT_APPEARANCE.zebra,
        liveIntervalMs: 500,
      },
    });
  },
}));
