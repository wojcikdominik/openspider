// KI-Vorschläge (08 AI-070 … AI-076, M4-V01): Typen und Aufrufe der Commands `ai.suggest*`. Pixelbreiten liefert
// ausschließlich der Kern (UI-038); das Frontend misst nie selbst.
import { client } from "../../../ipc/client";
import type { TFn } from "../../../i18n";

export const SUGGESTIONS_TAB = "AI Suggestions";
/** Title (AI-071), Meta Description (AI-072), H1 (AI-074) und Alt-Text (AI-073); Einträge für Alt-Texte sind Bilder. */
export const ELEMENTS = ["title", "meta_description", "h1", "alt"] as const;
export type ElementId = (typeof ELEMENTS)[number];
/** Nur Title und Meta Description haben Pixelbreite und SERP-Vorschau (AI-073, AI-074). */
export const hasSerp = (element: ElementId): boolean => element === "title" || element === "meta_description";
export type ReviewStatus = "Open" | "Accepted" | "Edited" | "Rejected";
/** Status aus AI-020 mit Tooltip (Nachtrag 24.11.2026, Q00-H1). */
export const OUTPUT_LIMIT_STATUS = "Error: Output limit reached";

export interface Candidate {
  index: number;
  value: string;
  length: number;
  pixelWidth: number | null;
  valid: boolean;
  violations: string[];
  round: number;
  selected: boolean;
}

export interface Accepted {
  value: string;
  length: number;
  pixelWidth: number | null;
  violations: string[];
  origin: "ai" | "edited";
  candidate: number | null;
  at: string;
}

export interface ElementDetail {
  element: ElementId;
  label: string;
  current: string | null;
  currentPixelWidth: number | null;
  status: string | null;
  /** Detailgrund zu `Skipped (image unavailable)` (AI-020). */
  statusDetail?: string | null;
  /** Einschätzung „dekorativ“ des Modells (nur Alt-Text). */
  decorative?: boolean | null;
  /** Einbindung, aus der der Kontext stammt (nur Alt-Text): `alt` `null` = kein Attribut. */
  image?: { alt: string | null; more: number; pages: number; page: string } | null;
  provisional?: boolean;
  violations?: string[];
  review?: ReviewStatus;
  accepted?: Accepted | null;
  model?: string | null;
  generatedAt?: string | null;
  focus?: string | null;
  rounds?: number;
  candidates: Candidate[];
}

export interface SuggestDetail {
  urlId: number;
  address: string | null;
  elements: ElementDetail[];
}

export interface CheckResult {
  value: string;
  length: number;
  pixelWidth: number;
  violations: string[];
  valid: boolean;
}

export interface ReviewResult {
  updated: number;
  accepted: number | null;
  skipped: number | null;
  /** Davon Bilder, deren Kandidat 1 „leer lassen“ ist (nur einzeln übernehmbar, AI-073). */
  decorative?: number | null;
  skippedUrlIds: number[] | null;
  errors: { urlId: number; error: string }[];
}

/** `ai.suggestImage`: das Bild als Data-URL oder der Grund, aus dem es nicht abrufbar ist. */
export interface ImageResult {
  dataUrl?: string;
  width?: number;
  height?: number;
  status?: string;
  detail?: string | null;
}

/** Zeile der Umsetzungskontrolle (AI-078). */
export interface ImplementationRow {
  address: string;
  element: ElementId;
  accepted: string;
  current: string | null;
  /** Dazu `URL not available (<Statuscode>)`, wenn die URL im neuen Crawl nicht 200 liefert. */
  status: "Implemented" | "Not Implemented" | "Changed Differently" | "URL not found" | `URL not available (${number})`;
}

export type ReviewAction = "accept" | "edit" | "reject" | "reset" | "acceptFirst";

export const suggestApi = {
  detail: (urlId: number, signal?: AbortSignal) => client.invoke<SuggestDetail>("ai.suggestDetail", { urlId }, signal),
  check: (args: { urlId: number; element: ElementId; value: string }, signal?: AbortSignal) =>
    client.invoke<CheckResult>("ai.suggestCheck", args, signal),
  review: (args: { urlIds: number[]; element: ElementId; action: ReviewAction; candidate?: number; value?: string }) =>
    client.invoke<ReviewResult>("ai.suggestReview", args),
  recheck: () => client.invoke<{ updated: number }>("ai.suggestRecheck", undefined),
  image: (urlId: number, signal?: AbortSignal) => client.invoke<ImageResult>("ai.suggestImage", { urlId }, signal),
  implementation: (previous: string, signal?: AbortSignal) =>
    client.invoke<{ rows: ImplementationRow[] }>("ai.suggestImplementation", { previous }, signal),
  focusImport: (csv: string) => client.invoke<{ imported: number; unknown: string[] }>("ai.suggestFocusImport", { csv }),
};

/** Kandidat, der beim Öffnen gewählt ist: der gewählte gültige, sonst der sichtbare erste. */
export function initialCandidate(el: ElementDetail | undefined): number | undefined {
  if (!el || el.candidates.length === 0) return undefined;
  return (el.candidates.find((c) => c.selected) ?? el.candidates[0]).index;
}

/** Verstoßcode (`pixel_width>561`, `duplicate_of:<Adresse>` …) als Text der UI-Sprache. */
export function violationText(t: TFn, code: string): string {
  const m = /^(length|pixel_width)([<>])(\d+)$/.exec(code);
  if (m) return t(`ai-suggestions-violation-${m[1]}-${m[2] === ">" ? "max" : "min"}`, { limit: Number(m[3]) });
  const colon = code.indexOf(":");
  const [name, arg] = colon > 0 ? [code.slice(0, colon), code.slice(colon + 1)] : [code, ""];
  switch (name) {
    case "empty":
    case "placeholder":
    case "line_break":
    case "quotes":
    case "filename":
    case "same_as_title":
      return t(`ai-suggestions-violation-${name}`);
    case "duplicate_of":
    case "duplicate_candidate":
    case "language":
    case "prefix":
      return t(`ai-suggestions-violation-${name}`, { arg });
    default:
      return code;
  }
}

/** Tooltip der Statuszelle (AI-020: `Error: Output limit reached`); sonst keiner. */
export function statusHint(t: TFn, status: string | null | undefined): string | undefined {
  return status === OUTPUT_LIMIT_STATUS ? t("ai-suggestions-tooltip-output-limit") : undefined;
}

/** Elemente, die zu einer Zeile gehören: Seiten haben Title, Meta Description und H1, Bilder den Alt-Text. */
export function offeredElements(detail: SuggestDetail | undefined): ElementId[] {
  const has = (id: ElementId) => !!detail?.elements.some((e) => e.element === id);
  if (has("alt") && !has("title")) return ["alt"];
  return ELEMENTS.filter((id) => hasSerp(id) || has(id));
}

/** Text eines Kandidaten; der leere Alt-Text eines dekorativen Bildes heißt „leer lassen“ (AI-073). */
export const candidateText = (t: TFn, element: ElementId, value: string): string =>
  element === "alt" && value === "" ? t("ai-suggestions-leave-empty") : value;

/** Grund, aus dem ein Bild nicht gezeigt bzw. nicht gesendet wurde (`status_detail`, AI-020). */
export function imageReason(t: TFn, status: string | null | undefined, detail: string | null | undefined): string {
  const known = ["robots", "private_target", "auth", "redirects", "timeout", "connection", "external", "external_consent"];
  if (detail && known.includes(detail)) return t(`ai-suggestions-image-${detail.replace("_", "-")}`);
  const http = /^http_(\d+)$/.exec(detail ?? "");
  if (http) return t("ai-suggestions-image-http", { code: http[1]! });
  switch (status) {
    case "Skipped (image too large)":
      return t("ai-suggestions-image-too-large");
    case "Skipped (image too small)":
      return t("ai-suggestions-image-too-small");
    default:
      return t("ai-suggestions-image-format");
  }
}

/** Titel und Beschreibung für die SERP-Vorschau des gewählten Kandidaten (UI-037, AI-076). */
export function serpTexts(detail: SuggestDetail | undefined, element: ElementId, text: string): { title: string; description: string } {
  const current = (id: ElementId) => detail?.elements.find((e) => e.element === id)?.current ?? "";
  return element === "title" ? { title: text, description: current("meta_description") } : { title: current("title"), description: text };
}
