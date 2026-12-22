// UI-149: search in the Overview. Filters only what the tree shows; counts, shares and selection stay untouched.
import { create } from "zustand";
import { filterLabel, tabLabel } from "../../../i18n/canon";
import type { TFn } from "../../../i18n";
import type { FilterInfo } from "../../../ipc/gen/FilterInfo";
import type { OverviewDto } from "../../../ipc/gen/OverviewDto";
import { SUMMARY_KEYS } from "./selection";

/** The search text survives a change of the sidebar tab, not a restart (no persistence). */
export const useOverviewSearch = create<{ text: string; setText(text: string): void }>(set => ({ text: "", setText: text => set({ text }) }));

/** Lower case per character with the start of each result unit in `text`, so that a match maps back to the original. */
function fold(text: string, lang: string): { folded: string; at: number[] } {
  let folded = "";
  const at: number[] = [];
  let offset = 0;
  for (const char of text) {
    const lower = char.toLocaleLowerCase(lang);
    for (let i = 0; i < lower.length; i++) at.push(offset);
    folded += lower;
    offset += char.length;
  }
  at.push(offset);
  return { folded, at };
}

export interface TextPart { text: string; match: boolean }

/** Splits a displayed name into matching and other parts (all occurrences); one plain part without a match. */
export function matchParts(text: string, search: string, lang: string): TextPart[] {
  const needle = fold(search.trim(), lang).folded;
  if (!needle) return [{ text, match: false }];
  const { folded, at } = fold(text, lang);
  const parts: TextPart[] = [];
  let done = 0;
  for (let i = folded.indexOf(needle); i >= 0; i = folded.indexOf(needle, i + needle.length)) {
    const [start, end] = [at[i]!, at[i + needle.length]!];
    if (end <= start) continue;
    if (start > done) parts.push({ text: text.slice(done, start), match: false });
    parts.push({ text: text.slice(start, end), match: true });
    done = end;
  }
  if (done < text.length) parts.push({ text: text.slice(done), match: false });
  return parts;
}

export interface OverviewMatches {
  /** Canonical keys of the visible Summary rows. */
  summary: ReadonlySet<string>;
  /** Visible filters by tab; a tab without entry is hidden, a matching tab header keeps all its filters. */
  tabs: ReadonlyMap<string, readonly FilterInfo[]>;
  empty: boolean;
}

/**
 * Substring search without regard to case and outer blanks over the displayed name and the canonical English name of
 * every filter, tab header and Summary row. `null` = no search active.
 */
export function searchOverview(data: OverviewDto, t: TFn, lang: string, search: string): OverviewMatches | null {
  const term = search.trim();
  if (!term) return null;
  const [shownNeedle, canonicalNeedle] = [fold(term, lang).folded, fold(term, "en").folded];
  const hit = (label: string, canonical: string) => fold(label, lang).folded.includes(shownNeedle) || fold(canonical, "en").folded.includes(canonicalNeedle);
  const summary = new Set(SUMMARY_KEYS.filter((key, i) => data.summary.some(row => row.key === key) && hit(t(`sidebar-summary-${i}`), key)));
  const tabs = new Map<string, readonly FilterInfo[]>();
  for (const tab of data.tabs) {
    if (hit(tabLabel(t, tab.tab), tab.tab)) { tabs.set(tab.tab, tab.filters); continue; }
    const filters = tab.filters.filter(filter => hit(filterLabel(t, filter), filter.id));
    if (filters.length > 0) tabs.set(tab.tab, filters);
  }
  return { summary, tabs, empty: summary.size === 0 && tabs.size === 0 };
}
