// SQL im Editor: Tokens für die Hervorhebung und Vorschläge für `q_`-Sichten und Spalten (AI-103), ohne Sprachpaket.
import type { Views } from "./api";

export interface SqlToken { from: number; to: number; cls: "keyword" | "string" | "number" | "comment" | "view" }

const KEYWORDS = new Set(("all and as asc between by case cast collate cross desc distinct else end except exists filter from full glob group having in "
  + "inner intersect is join left like limit natural not null nulls offset on or order outer over partition recursive right select then union using values "
  + "when where window with").split(" "));
const TOKEN = /--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)|'(?:[^']|'')*(?:'|$)|"(?:[^"]|"")*(?:"|$)|\b\d+(?:\.\d+)?\b|[A-Za-z_]\w*/g;

export function tokenizeSql(text: string): SqlToken[] {
  const out: SqlToken[] = [];
  for (const m of text.matchAll(TOKEN)) {
    const word = m[0];
    const cls = word.startsWith("--") || word.startsWith("/*") ? "comment"
      : word.startsWith("'") ? "string"
        : /^\d/.test(word) ? "number"
          : KEYWORDS.has(word.toLowerCase()) ? "keyword"
            : /^q_/i.test(word) ? "view" : null;
    if (cls) out.push({ from: m.index, to: m.index + word.length, cls });
  }
  return out;
}

export interface Completion { from: number; options: string[] }
export const MAX_OPTIONS = 12;

/** Ein Name, der ein Schlüsselwort oder „view“/„column“ ist, steht in Anführungszeichen. */
const quoted = (name: string) => (KEYWORDS.has(name.toLowerCase()) || /^(view|column)$/i.test(name) ? `"${name}"` : name);

/** Vorschläge an der Schreibmarke; `null` = keine. */
export function completeSql(text: string, pos: number, views: Views): Completion | null {
  if (tokenizeSql(text).some((tok) => (tok.cls === "string" || tok.cls === "comment") && tok.from < pos && pos <= tok.to)) return null;
  const before = text.slice(0, pos);
  const prefix = /[A-Za-z_]\w*$/.exec(before)?.[0] ?? "";
  const from = pos - prefix.length;
  const lead = before.slice(0, from);
  const aliases = new Map<string, string>();
  for (const m of text.matchAll(/\b(?:from|join)\s+(q_\w+)(?:\s+(?:as\s+)?([A-Za-z_]\w*))?/gi)) {
    const view = m[1]!.toLowerCase();
    if (!views[view]) continue;
    aliases.set(view, view);
    if (m[2] && !KEYWORDS.has(m[2].toLowerCase())) aliases.set(m[2].toLowerCase(), view);
  }
  const qualifier = /([A-Za-z_]\w*)\.$/.exec(lead)?.[1]?.toLowerCase();
  let names: string[];
  if (qualifier) {
    const view = aliases.get(qualifier);
    if (!view) return null;
    names = views[view]!;
  } else {
    if (!prefix) return null;
    const used = [...new Set(aliases.values())];
    const columns = (used.length ? used : Object.keys(views)).flatMap((v) => views[v]!);
    names = /\b(?:from|join)\s+$/i.test(lead) ? Object.keys(views) : [...new Set([...columns, ...Object.keys(views)])];
  }
  const wanted = prefix.toLowerCase();
  const options = names.filter((n) => n.startsWith(wanted) && n !== wanted).slice(0, MAX_OPTIONS).map(quoted);
  return options.length ? { from, options } : null;
}
