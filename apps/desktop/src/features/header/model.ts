import { create } from "zustand";
import type { CrawlModeDto } from "../../ipc/gen/CrawlModeDto";
import type { StartScope } from "../../ipc/gen/StartScope";

/** UI-003 deliberately defaults to HTTPS; CRAWL-001's HTTP default conflicts (reported by U03). */
export function normalizeInput(input: string): string | null {
  const url = parseInput(input);
  return url && !url.username && !url.password ? url.href : null;
}

/** CRAWL-001 (clarified 29.12.2026): the address a crawl uses, without its credentials; for display and comparison. */
export function startInput(input: string): string | null {
  const url = parseInput(input);
  if (!url) return null;
  url.username = "";
  url.password = "";
  return url.href;
}

/** The input of `crawl.validateStartUrl`, as entered: only the core removes credentials and says so. */
export function validationInput(input: string): string | null {
  return parseInput(input)?.href ?? null;
}

function parseInput(input: string): URL | null {
  const text = input.trim();
  if (!text || /[\r\n\t]/.test(text) || /^(?!https?:)[a-z][a-z\d+.-]*:/i.test(text) && !/^[^/:\s]+:\d+(?:\/|$)/.test(text)) return null;
  // Browser URL parsers differ in accepting spaces in authorities; enforce the UI contract first.
  const authority = text.replace(/^https?:\/\//i, "").split(/[/?#]/)[0] ?? "";
  if (/\s|%(?:20|09|0a|0d)/i.test(authority)) return null;
  try {
    const url = new URL(/^https?:\/\//i.test(text) ? text : `https://${text}`);
    if (!url.hostname || !["https:", "http:"].includes(url.protocol)) return null;
    return url;
  } catch {
    return null;
  }
}

export function missingFolderSlash(url: string | null, scope: StartScope): boolean {
  if (!url || scope !== "folder") return false;
  const path = new URL(url).pathname;
  return !path.endsWith("/") && !path.slice(path.lastIndexOf("/") + 1).includes(".");
}

/** The parts of a `keydown` the start URL field decides on. */
export type StartKey = Pick<KeyboardEvent, "key" | "keyCode" | "isComposing" | "defaultPrevented" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey">;

/**
 * UI-003/UI-113 (B4-ENTER): does this `keydown` in the start URL field start the crawl itself?
 *
 * The field has a suggestion list (`<datalist>`). Once it holds an entry, WebKit (and so WKWebView) hands Enter to its
 * suggestion picker and marks the `keydown` as handled: no `keypress` follows and the form is never submitted
 * implicitly. Enter is therefore handled on `keydown`, except
 * - while an IME composition is open or being committed (`isComposing`; Safari reports the committing Enter as
 *   `keyCode` 229 after `compositionend`),
 * - with a modifier (Mod+Enter is the global shortcut, UI-113; the others keep the native behaviour),
 * - right after the arrow keys moved into the suggestions: that Enter adopts the highlighted entry (native), the next
 *   one starts.
 */
export function enterStartsCrawl(e: StartKey, browsingSuggestions: boolean): boolean {
  if (e.key !== "Enter" || e.defaultPrevented || e.isComposing || e.keyCode === 229) return false;
  if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return false;
  return !browsingSuggestions;
}

/**
 * UI-113 (OS-Festlegung, Orchestrator 09.11.2026): is the address in the field another one than the start URL of the
 * paused crawl? An empty or invalid field, or a crawl without a known start URL, counts as unchanged: Enter then
 * resumes instead of replacing the crawl.
 */
export function startUrlDiffers(field: string | null, crawlStartUrl: string | null): boolean {
  if (!field || !crawlStartUrl) return false;
  const saved = startInput(crawlStartUrl);
  return !!saved && saved !== field;
}

export function rememberUrl(history: readonly string[], url: string): string[] {
  return [url, ...history.filter((u) => u !== url)].slice(0, 20);
}

/** Header choices are view state; the crawl itself is only mirrored from ticks. */
export const useHeader = create<{
  mode: CrawlModeDto;
  url: string;
  scope: StartScope;
}>(() => ({ mode: "spider", url: "", scope: "domain" }));
