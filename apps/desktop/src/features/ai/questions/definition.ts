// Fragendefinition im Formular des Fragen-Editors (08 AI-030, AI-032; M4-D06b). Der Text der JSON-Ansicht ist die einzige
// Quelle: Das Formular liest ihn und schreibt je Bedienung nur den geänderten Schlüssel zurück. Alles, was das Formular nicht
// zeigt (`thresholds`, `issues`, `segment`, `params`), bleibt unverändert stehen. Geprüft wird nur im Kern.
import { definitionText } from "./api";

export type Json = Record<string, unknown>;
export type InputItem = string | (Json & { field: string });
export type Subject = "page" | "image";

const isObject = (v: unknown): v is Json => v !== null && typeof v === "object" && !Array.isArray(v);

/** Felder aus 08 AI-032 in der Reihenfolge der Spec. */
export const PAGE_FIELDS = [
  "url", "title", "meta_description", "h1", "h2", "page_text", "word_count", "html_lang", "hreflang_self", "structured_data_types", "page_type", "image",
] as const;
/** Bildfragen: das Bild und seine Kontextfelder (08 AI-030, Nachtrag 26.11.2026). */
export const IMAGE_FIELDS = ["url", "image", "alt", "image_context"] as const;
const FIELD_ORDER: readonly string[] = [...PAGE_FIELDS, "alt", "image_context"];

export const fieldsOf = (subject: unknown): readonly string[] => (subject === "image" ? IMAGE_FIELDS : PAGE_FIELDS);

/** Reihenfolge der Schlüssel in der Fragendatei; ein neuer Schlüssel kommt an seine Stelle. */
const KEY_ORDER = ["id", "version", "name", "type", "instructions", "choices", "levels", "subject", "inputs", "scope", "thresholds", "issues", "segment", "params"];
/** Schlüssel, die nur die JSON-Ansicht zeigt. */
const JSON_ONLY = ["thresholds", "issues", "segment", "params"];

const textOrMissing = (v: unknown) => v === undefined || typeof v === "string";
const listOf = (v: unknown, ok: (x: unknown) => boolean) => v === undefined || (Array.isArray(v) && v.every(ok));

/** Definition aus dem Text; `null`, wenn das Formular sie nicht ohne Verlust darstellen kann (kein JSON, andere Formen). */
export function readDefinition(text: string): Json | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isObject(value)) return null;
  const scope = value.scope;
  const ok =
    ["id", "version", "name", "type", "instructions", "subject"].every((k) => textOrMissing(value[k])) &&
    listOf(value.inputs, (i) => typeof i === "string" || (isObject(i) && typeof i.field === "string")) &&
    listOf(value.choices, (c) => isObject(c) && textOrMissing(c.value) && textOrMissing(c.description)) &&
    listOf(value.levels, (l) => isObject(l) && textOrMissing(l.label) && textOrMissing(l.description)) &&
    (scope === undefined ||
      (isObject(scope) &&
        listOf(scope.content_types, (x) => typeof x === "string") &&
        listOf(scope.status_codes, (x) => typeof x === "string" || typeof x === "number") &&
        (scope.indexable_only === undefined || typeof scope.indexable_only === "boolean") &&
        textOrMissing(scope.segment)));
  return ok ? value : null;
}

/** Setzt (bzw. entfernt mit `undefined`) einen Schlüssel; die übrigen behalten Wert und Reihenfolge. */
export function withKey(def: Json, key: string, value: unknown): Json {
  const entries = Object.entries(def);
  const at = entries.findIndex(([k]) => k === key);
  if (value === undefined) return Object.fromEntries(entries.filter(([k]) => k !== key));
  if (at >= 0) entries[at] = [key, value];
  else {
    const rank = KEY_ORDER.indexOf(key);
    const before = entries.findIndex(([k]) => KEY_ORDER.indexOf(k) > rank);
    entries.splice(before < 0 ? entries.length : before, 0, [key, value]);
  }
  return Object.fromEntries(entries);
}

export const toText = (def: Json): string => definitionText(def);

export const inputsOf = (def: Json): InputItem[] => (def.inputs as InputItem[] | undefined) ?? [];
export const fieldOf = (item: InputItem): string => (typeof item === "string" ? item : item.field);
export const inputOf = (inputs: readonly InputItem[], field: string): InputItem | undefined => inputs.find((i) => fieldOf(i) === field);
export const isRequired = (item: InputItem | undefined): boolean => typeof item === "object" && item.required === true;
export const maxChars = (item: InputItem | undefined): unknown => (typeof item === "object" ? item.max_chars : undefined);

/**
 * Wählt ein Feld (an seine Stelle in der Reihenfolge der Spec) bzw. entfernt es. Ein schon gewähltes Feld kommt nicht ein
 * zweites Mal dazu (08 AI-030, K4-92); Abwählen entfernt auch doppelte Einträge aus der JSON-Ansicht.
 */
export function selectInput(inputs: readonly InputItem[], field: string, on: boolean): InputItem[] {
  if (!on) return inputs.filter((i) => fieldOf(i) !== field);
  if (inputOf(inputs, field) !== undefined) return [...inputs];
  const rank = FIELD_ORDER.indexOf(field);
  const before = inputs.findIndex((i) => FIELD_ORDER.indexOf(fieldOf(i)) > rank);
  const next = [...inputs];
  next.splice(before < 0 ? next.length : before, 0, field);
  return next;
}

/** Ändert Pflichtfeld bzw. Höchstlänge; ohne beide steht nur der Feldname (08 AI-030, K4-93). */
export function editInput(inputs: readonly InputItem[], field: string, change: { required?: boolean; max_chars?: unknown }): InputItem[] {
  const at = inputs.findIndex((i) => fieldOf(i) === field);
  return inputs.map((item, i) => {
    if (i !== at) return item;
    const next: Json = { ...(typeof item === "string" ? { field: item } : item) };
    if ("max_chars" in change) next.max_chars = change.max_chars;
    if ("required" in change) next.required = change.required;
    if (next.max_chars === undefined) delete next.max_chars;
    if (next.required !== true) delete next.required;
    return Object.keys(next).length === 1 ? field : (next as InputItem);
  });
}

/** Eingabe einer Zahl: leer → kein Wert, Ziffern → Zahl; anderes bleibt Text, damit der Kern es beanstandet. */
export function numberInput(text: string): unknown {
  const v = text.trim();
  if (v === "") return undefined;
  return /^\d{1,9}$/.test(v) ? Number(v) : v;
}

/** Setzt ein Feld des Geltungsbereichs; ohne Felder entfällt `scope` (Standard-Geltungsbereich, K4-45). */
export function withScope(def: Json, key: string, value: unknown): Json {
  const scope: Json = { ...((def.scope as Json | undefined) ?? {}) };
  if (value === undefined) delete scope[key];
  else scope[key] = value;
  return withKey(def, "scope", Object.keys(scope).length === 0 ? undefined : scope);
}

/** Beim Wechsel von Typ oder Gegenstand beiseitegelegte Teile, damit ein Zurückwechseln nichts verliert. */
export interface Stash {
  choices?: unknown;
  levels?: unknown;
  inputs: Partial<Record<string, InputItem[]>>;
}

/** Typwechsel: nur die zum Typ gehörende Liste bleibt in der Definition (`predicate`: keine, 08 AI-030). */
export function withType(def: Json, type: string, stash: Stash): Json {
  if (def.choices !== undefined) stash.choices = def.choices;
  if (def.levels !== undefined) stash.levels = def.levels;
  const empty = (key: string) => [{ [key]: "", description: "" }, { [key]: "", description: "" }];
  let next = withKey(def, "type", type);
  next = withKey(next, "choices", type === "choice" ? (stash.choices ?? empty("value")) : undefined);
  return withKey(next, "levels", type === "score" ? (stash.levels ?? empty("label")) : undefined);
}

/** Wechsel zwischen Seiten- und Bildfrage: nur zulässige Felder bleiben gewählt; eine Bildfrage braucht `image`. */
export function withSubject(def: Json, subject: Subject, stash: Stash): Json {
  if (def.subject === subject) return def;
  const current = inputsOf(def);
  if (typeof def.subject === "string") stash.inputs[def.subject] = current;
  const allowed = fieldsOf(subject);
  let inputs = stash.inputs[subject] ?? current.filter((i) => allowed.includes(fieldOf(i)));
  if (subject === "image") inputs = selectInput(inputs, "image", true);
  return withKey(withKey(def, "subject", subject), "inputs", inputs);
}

/** Vorhandene Schlüssel, die nur die JSON-Ansicht zeigt. */
export const jsonOnlyKeys = (def: Json): string[] => Object.keys(def).filter((k) => JSON_ONLY.includes(k) || !KEY_ORDER.includes(k));
