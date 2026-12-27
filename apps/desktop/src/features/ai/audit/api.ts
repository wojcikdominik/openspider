// Anbindung des Maßnahmenplans (M4-M01; 08 AI-106, AI-107) an `ai.audit*`. Reihenfolge, Zahlen und Texte des Berichts kommen
// fertig aus dem Kern; die Oberfläche zeigt sie nur an.
import { ai } from "../../../ipc/ai";
import { client } from "../../../ipc/client";
import { describeError, type CmdError } from "../../../ipc/errors";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";
import type { TFn } from "../../../i18n";
import { runMessage } from "../run";

export interface AuditOptions {
  language: "de" | "en";
  scope: "top10" | "top20" | "all";
  audience: "management" | "implementation";
  segment: string | null;
  examples: boolean;
}

export type Inline = { text: string } | { number: { text: string; key: string } } | { address: string };
export type Line = Inline[];
export type Block =
  | { section: string }
  | { subsection: Line }
  | { paragraph: Line }
  | { note: string }
  | { table: { header: string[]; rows: Line[][] } }
  | { list: { ordered: boolean; items: Line[] } };

export interface Plan {
  options: AuditOptions;
  language: "de" | "en";
  title: string;
  blocks: Block[];
  fileName: string;
}

export interface AuditState {
  segments: string[];
  plan: Plan | null;
}

export interface RunResult {
  end: string;
  requests: number;
  statuses: Record<string, number>;
  removedNumbers: number;
  created: boolean;
  commitErrors: string[];
  /** Segmente, deren Zahlen noch ausstehen und deshalb im Plan fehlen (CRAWL-134). */
  pendingSegments?: string[];
}

export const FORMATS = ["html", "pdf", "docx", "markdown", "facts"] as const;
export type Format = (typeof FORMATS)[number];
export const EXTENSIONS: Record<Format, string> = { html: "html", pdf: "pdf", docx: "docx", markdown: "md", facts: "json" };

export interface ExportOptions {
  format: Format;
  logoPath: string | null;
  headingColor: string | null;
}

const json = (v: unknown) => v as JsonValue;

export const auditApi = {
  plan: (o: AuditOptions) => ai.auditPlan(json(o)),
  get: async (signal?: AbortSignal) => (await ai.auditGet(null, signal)) as unknown as AuditState,
  export: async (o: ExportOptions, path: string) => (await ai.auditExport(json({ ...o, path }))) as unknown as { path: string },
};

/** Vorgeschlagener Dateiname: der Name des Berichts, die Fakten heißen immer `audit-facts.json`. */
export const exportName = (plan: Plan, format: Format) => (format === "facts" ? "audit-facts.json" : `${plan.fileName}.${EXTENSIONS[format]}`);

/** Dateiauswahl der App; `null` = keine native Auswahl (Browser/Bridge), dann nur das Pfadfeld. */
export interface AuditDesktop {
  openLogo(title: string): Promise<string | null> | null;
  save(title: string, name: string): Promise<string | null> | null;
}

export const nativeAuditDesktop: AuditDesktop = {
  openLogo(title) {
    if (client.transportName !== "tauri") return null;
    return client.invoke<string | null>("dialog.open", { options: { title, multiple: false, directory: false, filters: [{ name: "PNG/SVG", extensions: ["png", "svg"] }] } });
  },
  save(title, name) {
    if (client.transportName !== "tauri") return null;
    return client.invoke<string | null>("dialog.save", { options: { title, defaultPath: name } });
  },
};

const KEYS: Record<string, string> = {
  "err-ai-audit-segment": "ai-audit-err-segment",
  "err-ai-audit-segment-pending": "ai-audit-err-segment-pending",
  "err-ai-audit-facts": "ai-audit-err-facts",
  "err-ai-audit-no-plan": "ai-audit-err-no-plan",
  "err-ai-audit-logo": "ai-audit-err-logo",
  "err-ai-audit-logo-size": "ai-audit-err-logo-size",
  "err-ai-audit-color": "ai-audit-err-color",
  "err-ai-audit-pdf": "ai-audit-err-pdf",
  "err-ai-audit-pdf-chromium": "ai-audit-err-pdf-chromium",
  "err-crawl-readonly": "ai-audit-err-readonly",
  "err-no-crawl": "ai-audit-no-crawl",
};

/** Fehlertext in der UI-Sprache. */
export function auditErrorText(t: TFn, e: CmdError): string {
  const key = KEYS[e.messageKey];
  if (key) return t(key);
  const path = String((e.args as Record<string, unknown> | null)?.path ?? "");
  if (e.messageKey === "err-file-not-found") return t("ai-audit-err-missing", { path });
  if (e.messageKey === "err-io") return t("ai-audit-err-io", { path });
  if (e.messageKey.startsWith("err-ai-")) return runMessage(e, t);
  const text = describeError(t, e).text;
  return text && text !== e.messageKey ? text : t("ai-audit-err-other", { detail: e.detail ?? e.code });
}
