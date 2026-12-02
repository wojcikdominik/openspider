// Gemeinsame Helfer für die Prüfungen aus 08 AI-025 (Aktualität von Standardmodellen und Preistabelle): Lesen der
// Standardmodelle aus resources/ai/task-defaults.json (AI-011) und der Preistabelle resources/ai/pricing.json (AI-010),
// Kalendertage in UTC. Genutzt vom Release-Check (scripts/release/ai-data-age.mjs) und vom wöchentlichen CI-Check
// (scripts/ai/catalog-check.mjs). Nur Node-Bordmittel.
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
export const DEFAULTS_FILE = 'resources/ai/task-defaults.json';
export const PRICING_FILE = 'resources/ai/pricing.json';
/** Frist aus AI-025: Prüfdatum bzw. Abschaltdatum höchstens 120 Tage entfernt. */
export const MAX_AGE_DAYS = 120;

const DAY_MS = 86_400_000;

/** `YYYY-MM-DD` → Tage seit 1970-01-01 (UTC); `null` bei ungültigem Datum. */
export function parseDay(text) {
  if (typeof text !== 'string') return null;
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!m) return null;
  const [year, month, day] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const ms = Date.UTC(year, month - 1, day);
  const back = new Date(ms);
  if (back.getUTCFullYear() !== year || back.getUTCMonth() !== month - 1 || back.getUTCDate() !== day) return null;
  return ms / DAY_MS;
}

/** Tage seit 1970-01-01 → `YYYY-MM-DD`. */
export function formatDay(days) {
  return new Date(days * DAY_MS).toISOString().slice(0, 10);
}

/** Heutiger Kalendertag in UTC (Tag des Laufs). */
export function todayUtc(now = Date.now()) {
  return Math.floor(now / DAY_MS);
}

/**
 * Prüftag aus `--today <YYYY-MM-DD>` bzw. Umgebungsvariable (feste Testuhr), sonst heute (UTC).
 * Ein ungültiger Wert ist ein Fehler, damit eine falsch gesetzte Testuhr nicht still auf „heute“ fällt.
 */
export function resolveToday(value) {
  if (value === undefined || value === '') return todayUtc();
  const day = parseDay(value);
  if (day === null) throw new Error(`Ungültiger Prüftag „${value}“ (erwartet YYYY-MM-DD)`);
  return day;
}

export function readJson(root, file) {
  const path = resolve(root, file);
  try {
    return JSON.parse(readFileSync(path, 'utf8'));
  } catch (error) {
    throw new Error(`${file}: nicht lesbar (${error.message})`);
  }
}

export const refKey = ref => `${ref.provider}/${ref.model}/${ref.endpoint}`;

/**
 * Alle Standardmodelle (Modell und Ersatzliste je Aufgabe) als eindeutige Tripel (Anbieter, Modell, Endpunkt) in der
 * Reihenfolge des ersten Auftretens, je Tripel die Fundstellen (`tasks.<aufgabe>.model`, `tasks.<aufgabe>.fallback[i]`).
 * `model: null` (Vorschlag ausstehend, AI-011) ist kein Standardmodell.
 */
export function defaultModelRefs(defaults) {
  const refs = new Map();
  for (const [task, entry] of Object.entries(defaults?.tasks ?? {})) {
    const candidates = [[`tasks.${task}.model`, entry?.model], ...(entry?.fallback ?? []).map((ref, i) => [`tasks.${task}.fallback[${i}]`, ref])];
    for (const [where, ref] of candidates) {
      if (!ref || typeof ref !== 'object') continue;
      const { provider, model, endpoint } = ref;
      if (![provider, model, endpoint].every(v => typeof v === 'string' && v !== '')) {
        throw new Error(`${where}: Anbieter, Modell und Endpunkt erwartet`);
      }
      const key = refKey(ref);
      if (!refs.has(key)) refs.set(key, { provider, model, endpoint, where: [] });
      refs.get(key).where.push(where);
    }
  }
  return [...refs.values()];
}

/** Preiseinträge der Tabelle je Tripel. */
export function priceIndex(pricing) {
  const index = new Map();
  for (const entry of pricing?.prices ?? []) index.set(refKey(entry), entry);
  return index;
}
