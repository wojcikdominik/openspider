// Formen der KI-Konten (M4-U03): `ai.accountsList` (Sicht) und `ai.accountsTest` (eine Aktion je Aufruf, lang laufend:
// `OpHandle`, Ergebnis die neue Sicht über `Tick.ops`). Der Kern liefert JSON nach `crates/os-app/src/dto/ai_accounts.rs`;
// Status, Preise und Fähigkeiten rechnet der Kern, die Oberfläche zeigt sie nur an. Kein Feld enthält einen Schlüssel.
import { useMemo } from "react";
import { create } from "zustand";
import { ai } from "../../../../ipc/ai";
import { IpcError, localError, toCmdError } from "../../../../ipc/errors";
import type { CmdError } from "../../../../ipc/gen/CmdError";
import type { OpStatus } from "../../../../ipc/gen/OpStatus";
import type { JsonValue } from "../../../../ipc/gen/serde_json/JsonValue";
import { useSession } from "../../../../state/session";

export type Provider = "anthropic" | "openai" | "openrouter" | "ollama" | "gemini";
/** Die fünf KI-Einträge (AI-009, Nachtrag 28.11.2026: Gemini ab 1.2). */
export const PROVIDERS: readonly Provider[] = ["anthropic", "openai", "openrouter", "ollama", "gemini"];

/** Anbieterkennung eines eigenen Endpunkts (04 INTEG-161). */
export type CustomId = `custom:${string}`;
export type AccountId = Provider | CustomId;
export const isCustom = (id: string): id is CustomId => id.startsWith("custom:");

export type AccountState = "disconnected" | "connecting" | "connected" | "error";

export type AccountError =
  | { kind: "http"; status: number; message: string }
  | { kind: "timeout"; seconds: number }
  | { kind: "unreachable"; url: string }
  | { kind: "missing-key" }
  | { kind: "failed"; message: string }
  | { kind: "origin-changed" }
  | { kind: "not-compatible" }
  | { kind: "models-not-found"; message: string }
  | { kind: "no-model" };

export interface KeyView {
  status: "present" | "missing" | "keychain-unavailable" | "not-required" | "origin-changed";
  source: "environment" | "session" | "keychain" | null;
  masked: string | null;
  envVar: string | null;
  message: string | null;
}

export interface BalanceView {
  limit: string | null;
  limitRemaining: string | null;
  unlimited: boolean;
  limitReset: string | null;
  usageTotal: string | null;
  usageDay: string | null;
  usageWeek: string | null;
  usageMonth: string | null;
  error: string | null;
}

export type StructuredMode = "schema" | "json" | "none";
export interface CustomCapabilities {
  text: boolean | null;
  structured: StructuredMode | null;
  vision: boolean | null;
  embeddings: boolean | null;
}
export type CustomBilling = { mode: "price"; inputPerMillion: string; outputPerMillion: string } | { mode: "free" } | { mode: "unpriced" };
export interface CustomModel {
  name: string;
  /** Eigene Angaben; sie gelten vor der Prüfung. */
  stated: CustomCapabilities;
  checked: CustomCapabilities;
  checkedAt: string | null;
  maxOutputTokens: number | null;
  contextLength: number | null;
  limitParam: "max_tokens" | "max_completion_tokens";
  billing: CustomBilling | null;
  rpm: number | null;
}
export interface CustomHeader {
  name: string;
  /** Bei `secret` immer leer; der Wert liegt im Schlüsselbund. */
  value: string;
  secret: boolean;
}
/** Definition eines eigenen Endpunkts (`aiApp.customEndpoints[]`). */
export interface CustomDefinition {
  id: string;
  name: string;
  baseUrl: string;
  modelsPath: string;
  chatPath: string;
  embeddingsPath: string;
  usesKey: boolean;
  keyHeader: string;
  headers: CustomHeader[];
  models: CustomModel[];
  concurrentRequests: number | null;
  timeoutSeconds: number | null;
  euStatement: boolean;
  unpricedRequestLimit: number;
}
export interface CustomEndpointView {
  definition: CustomDefinition;
  origin: string;
  host: string;
  loopback: boolean;
  unencrypted: boolean;
  concurrentRequests: number;
  timeoutSeconds: number;
  discovered?: string[];
  models: { name: string; text: boolean; structured: StructuredMode; vision: boolean; embeddings: boolean; billing: "price" | "free" | "unpriced" | "unknown" }[];
}

export interface AccountView {
  provider: AccountId;
  state: AccountState;
  error: AccountError | null;
  key: KeyView;
  modelCount: number | null;
  balance: BalanceView | null;
  serverUrl: string | null;
  defaultServerUrl: string | null;
  live: boolean;
  custom?: CustomEndpointView;
}

export interface PriceView {
  inputPerMillion: string;
  outputPerMillion: string;
  cacheReadPerMillion: string;
  cacheWritePerMillion: string;
  batchDiscountPercent: string | null;
  longContextFrom: number | null;
  regionalUpliftPercent: string | null;
  perRequest: string;
  perImage: string;
  source: "api" | "table" | "user";
  verifiedAt: string | null;
  stale: boolean;
}

export interface CapabilitiesView {
  text: boolean;
  structuredOutput: boolean;
  vision: boolean;
  embeddings: boolean;
  decisions: boolean;
  batch: boolean;
  pricesViaApi: boolean;
  local: boolean;
}

export interface ModelView {
  provider: string;
  model: string;
  endpoint: string;
  name: string | null;
  context: number | null;
  live: boolean;
  capabilities: CapabilitiesView;
  capabilitiesKnown: boolean;
  capabilitySource: "live" | "catalog" | "custom";
  /** Eigener Endpunkt: Weg der strukturierten Ausgabe. */
  structuredMode?: StructuredMode;
  price: PriceView | null;
  overridden: boolean;
  /** Rechnet in Ollamas Cloud statt auf diesem Rechner (AI-006). */
  cloud?: boolean;
}

export interface AccountsView {
  accounts: AccountView[];
  models: ModelView[];
  live: Record<string, boolean>;
}

export interface PriceInput {
  inputPerMillion?: string;
  outputPerMillion?: string;
  cacheReadPerMillion?: string;
  cacheWritePerMillion?: string;
  perRequest?: string;
  perImage?: string;
}

export type AccountAction =
  | { action: "connect"; provider: AccountId }
  | { action: "disconnect"; provider: AccountId }
  | { action: "saveEndpoint"; create: boolean; endpointDefinition: CustomDefinition; key?: string; secretHeaders: Record<string, string>; remember: boolean }
  | { action: "removeEndpoint"; provider: CustomId }
  | { action: "checkCapabilities"; provider: CustomId; model: string }
  | { action: "saveKey"; provider: AccountId; key: string; remember: boolean }
  | { action: "removeKey"; provider: AccountId }
  | { action: "setPrice"; provider: string; model: string; endpoint: string; price: PriceInput }
  | { action: "removePrice"; provider: string; model: string; endpoint: string }
  | { action: "resetPrices" };

export const modelKey = (m: { provider: string; model: string; endpoint: string }): string => `${m.provider}|${m.model}|${m.endpoint}`;

/** Wartet auf das Ende einer Operation (Stand aus den Ticks, `useSession().ops`). */
function waitForOp(opId: string): Promise<OpStatus> {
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

export const accountsApi = {
  list: async (): Promise<AccountsView> => (await ai.accountsList()) as unknown as AccountsView,
  /** Führt eine Aktion aus und wartet auf das Ende der Operation; Ergebnis ist die neue Sicht. */
  async act(args: AccountAction): Promise<AccountsView> {
    const handle = await ai.accountsTest(args as unknown as JsonValue);
    const op = await waitForOp(handle.opId);
    if (op.state === "done") return op.result as unknown as AccountsView;
    if (op.error) throw new IpcError(op.error);
    throw new IpcError(localError("Cancelled", "err-cancelled"));
  },
};

interface AccountsStore {
  view: AccountsView | null;
  error: CmdError | null;
  /** Anbieter mit laufendem „Verbinden“ (Anzeige `Verbinde…` bis zum Ende der Operation). */
  pending: Partial<Record<AccountId, boolean>>;
}

/** Fensterweiter Stand der Konten: dieselbe Komponente im Dialog „API-Zugriff“ und im Reiter „Konten“. */
export const useAccounts = create<AccountsStore>(() => ({ view: null, error: null, pending: {} }));

const NO_ACCOUNTS: AccountView[] = [];
/** Eingerichtete eigene Endpunkte in der Reihenfolge der Einstellungen. */
export function useCustomAccounts(): AccountView[] {
  const accounts = useAccounts((s) => s.view?.accounts ?? NO_ACCOUNTS);
  return useMemo(() => accounts.filter((a) => a.custom), [accounts]);
}

export async function reloadAccounts(): Promise<AccountsView | null> {
  try {
    const view = await accountsApi.list();
    useAccounts.setState({ view, error: null });
    return view;
  } catch (e) {
    useAccounts.setState({ error: toCmdError(e) });
    return null;
  }
}

/** Aktion mit anschließender Aktualisierung des Stands; Fehler werden zurückgegeben, nicht geworfen. */
export async function runAccountAction(args: AccountAction): Promise<CmdError | null> {
  const provider = "provider" in args && args.action === "connect" ? args.provider : null;
  if (provider) useAccounts.setState((s) => ({ pending: { ...s.pending, [provider]: true } }));
  try {
    const view = await accountsApi.act(args);
    useAccounts.setState({ view, error: null });
    return null;
  } catch (e) {
    await reloadAccounts();
    return toCmdError(e);
  } finally {
    if (provider) useAccounts.setState((s) => ({ pending: { ...s.pending, [provider]: false } }));
  }
}
