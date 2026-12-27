// Datenwege von „Frag den Crawl“ (08 AI-100 bis AI-105); Gegenstück: crates/os-app/src/commands/ai_ask.rs.
import type { TFn } from "../../../i18n";
import { ai } from "../../../ipc/ai";
import type { CmdError } from "../../../ipc/errors";
import type { RuleNode } from "../../../ipc/gen/RuleNode";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";

export interface QueryError { kind: "rejected" | "sql" | "timed_out" | "memory_limit" | "failed"; message: string }
export interface Attempt {
  sql: string;
  explanation: string;
  assumptions: string[];
  model: string;
  costMicroUsd: number;
  cached: boolean;
  error: QueryError | null;
}
export interface ResultInfo { resultId: number; columns: string[]; total: number; notice: string | null; hasAddress: boolean }
export interface Answer {
  attempts: Attempt[];
  result: ResultInfo | null;
  /** Die letzte Abfrage wartet auf „Ausführen“. */
  waits: boolean;
  stopped: CmdError | null;
  canCorrect: boolean;
}
export interface Execution { result: ResultInfo | null; error: QueryError | null; canCorrect: boolean }
export type Views = Record<string, string[]>;
export interface StoredQuery { id: number; name: string; question: string; sql: string; createdAt: string }
/** Im Profil gespeichert, für jeden Crawl (AI-105). */
export interface ProfileQuery { profile: string; name: string; question: string; sql: string }
export interface Queries { saved: StoredQuery[]; history: StoredQuery[]; inProfiles: ProfileQuery[]; profiles: string[] }
export interface Limits { timeoutSecs: number; rowLimit: number }
export interface AskArgs extends Limits { question: string; samples: boolean; confirm: boolean; rounds: number; correct: boolean; confirmed: boolean }
export type Cell = string | number | boolean | null;

const arg = (value: object) => value as unknown as JsonValue;
const result = async <T>(value: Promise<JsonValue>) => (await value) as unknown as T;

export const askApi = {
  schema: () => result<{ text: string; views: Views }>(ai.askSchema()),
  /** Leere Frage: Es ist keine mehr geplant. */
  plan: (question: string, samples: boolean) => ai.askPlan({ question, samples }),
  run: (args: AskArgs) => ai.askRun(arg(args)),
  execute: (args: Limits & { sql: string; name: string; rounds: number }) => result<Execution>(ai.askExecute(arg(args))),
  rows: (resultId: number, offset: number, limit: number) => result<{ rows: Cell[][] }>(ai.askRows({ resultId, offset, limit })),
  filter: (resultId: number) => result<{ tab: string; tree: RuleNode; addresses: number }>(ai.askFilter({ resultId })),
  queries: async (): Promise<Queries> => ({ saved: [], history: [], inProfiles: [], profiles: [], ...(await result<Partial<Queries>>(ai.askQueries())) }),
  /** `profile` leer: in der Crawl-Datei. */
  save: (name: string, question: string, sql: string, profile = "") => ai.askSave({ name, question, sql, ...(profile && { profile }) }),
  remove: (id: number) => ai.askDelete({ id }),
  removeFromProfile: (profile: string, name: string) => ai.askDelete({ profile, name }),
};

/** Meldungen des Kerns, die `ai/run` nicht kennt; `null` = dort nachsehen. */
export function askMessage(error: CmdError, t: TFn): string | null {
  const args = (error.args ?? {}) as Record<string, unknown>;
  switch (error.messageKey) {
    case "err-ask-question": return t("ask-err-question");
    case "err-ask-rounds": return t("ask-err-rounds");
    case "err-ask-consent": return t("ask-err-consent");
    case "err-ask-no-provider": return t("ask-err-no-provider");
    case "err-ask-status": return t("ask-err-status", { status: String(args.status ?? "") });
    case "err-ask-nothing-to-correct": return t("ask-err-nothing-to-correct");
    case "err-ask-limits": return t("ask-err-limits");
    case "err-ask-no-result": return t("ask-err-no-result");
    case "err-ask-no-addresses": return t("ask-err-no-addresses");
    case "err-ask-too-many-addresses": return t("ask-err-too-many-addresses", { max: Number(args.max ?? 0) });
    case "err-ask-name": return t("ask-err-name");
    default: return null;
  }
}
