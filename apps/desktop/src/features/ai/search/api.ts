// Anbindung des Bereichs „KI-Suche“ (M4-S02; 08 AI-121, AI-123) an `ai.searchRun` (Katalog M4-F02, lang laufend). Der
// Kern liefert nach jedem Lauf den gespeicherten Stand `{catalog, access, llms}`; `tasks: ["results"]` liest ihn nur.
import { ai } from "../../../ipc/ai";
import { IpcError, localError, toCmdError, type CmdError } from "../../../ipc/errors";
import type { AiRunArgs } from "../../../ipc/gen/AiRunArgs";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import { useSession } from "../../../state/session";

export type Category = "training" | "search" | "user-fetch" | "control-token";

export interface CatalogEntry {
  token: string;
  operator: string;
  category: Category;
  deprecated: boolean;
  replacedBy: string | null;
  defaultSelected: boolean;
}

/** Zeile des Reports „AI Crawler Access“ (`os_analyze::ai_search::access::StoredRow`). */
export interface AccessRow {
  host: string;
  token: string;
  operator: string;
  category: Category;
  matchedGroup: string;
  homepageAllowed: boolean;
  blockedUrls: number;
  totalUrls: number;
  blockedPct: string;
  access: "Allowed" | "Partially Blocked" | "Blocked" | "No robots.txt" | "robots.txt Error";
  matchedRule: string;
  matchedRuleLine: number | null;
  note: string;
  noteKind: "" | "control-token" | "robots-not-fetched";
}

export interface StoredAccess {
  evaluatedAt: string;
  defaultSelection: boolean;
  tokens: string[];
  unreachablePolicy: string;
  rows: AccessRow[];
}

export interface Finding {
  code: string;
  severity: "error" | "warning";
  line: number;
  detail: string;
}

export interface LinkCheck {
  line: number;
  title: string;
  href: string;
  url: string;
  optional: boolean;
  internal: boolean;
  source: "crawl" | "fetched" | "external" | "not_checked" | "blocked_by_robots" | "invalid";
  statusCode: number | null;
  indexable: boolean | null;
}

/** Zeile des Bereichs „llms.txt“ (`os_analyze::ai_search::llms_txt::LlmsFile`). */
export interface LlmsFile {
  host: string;
  file: "llms.txt" | "llms-full.txt";
  url: string;
  state: "checked" | "missing" | "no_response" | "blocked_by_robots";
  statusCode: number | null;
  contentType: string;
  size: number | null;
  readBytes: number;
  encoding: string;
  valid: boolean | null;
  errors: number;
  warnings: number;
  sections: number;
  links: number;
  brokenLinks: number;
  nonIndexableLinks: number;
  externalLinks: number;
  findings: Finding[];
  linkChecks: LinkCheck[];
}

export interface LlmsOptions {
  crawlLinks: boolean;
  sizeWarningBytes: number;
}

export interface StoredLlms {
  checkedAt: string;
  options: LlmsOptions;
  files: LlmsFile[];
}

export interface SearchResults {
  catalog: CatalogEntry[];
  access: StoredAccess | null;
  llms: StoredLlms | null;
}

/** Argumente von `ai.searchRun`: `AiRunArgs` plus Auswahl der Tokens und Optionen von AI-123. */
export type SearchRunArgs = AiRunArgs & { tokens?: string[] | null; llms?: Partial<LlmsOptions> };

export const DEFAULT_SIZE_WARNING_MB = 10;

/** Wartet auf das Ende einer Operation (Stand aus den Ticks, `useSession().ops`). */
export function waitForOp(opId: string): Promise<OpStatus> {
  return new Promise((resolve) => {
    const check = (ops: Record<string, OpStatus>): boolean => {
      const op = ops[opId];
      if (op && op.state !== "running") {
        resolve(op);
        return true;
      }
      return false;
    };
    if (check(useSession.getState().ops)) return;
    const unsubscribe = useSession.subscribe((s) => {
      if (check(s.ops)) unsubscribe();
    });
  });
}

/** Startet `ai.searchRun` und liefert das gespeicherte Ergebnis; Fehler als `CmdError`. */
export async function runSearch(args: SearchRunArgs): Promise<SearchResults> {
  const handle = await ai.searchRun({ sample: null, budgetMicroUsd: null, ...args } as AiRunArgs);
  const op = await waitForOp(handle.opId);
  if (op.state === "done") return op.result as unknown as SearchResults;
  if (op.error) throw new IpcError(op.error);
  throw new IpcError(localError("Cancelled", "err-cancelled"));
}

/** Liest das gespeicherte Ergebnis ohne neue Prüfung. */
export function loadResults(): Promise<SearchResults> {
  return runSearch({ tasks: ["results"] });
}

export function errorOf(e: unknown): CmdError {
  return toCmdError(e);
}
