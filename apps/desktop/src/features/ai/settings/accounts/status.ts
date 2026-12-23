// Reine Logik der KI-Konten (M4-U03): Statustext nach INTEG-001 (genau einer der vier Zustände, Texte des Dialogs
// „API-Zugriff“), Fehlermeldung, erlaubte Aktionen und die Meldung „nicht mehr verfügbar“ (AI-010, Format INTEG-160).
import type { TFn } from "../../../../i18n";
import type { ModelRef, TaskRow } from "../api";
import type { AccountError, AccountState, AccountView, AccountsView } from "./api";

/** Anzeigename eines Anbieters (Eigenname, nicht übersetzt). */
export const PROVIDER_NAME: Record<string, string> = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  openrouter: "OpenRouter",
  ollama: "Ollama",
  gemini: "Gemini",
};

/** Anzeigename eines Kontos (eigene Endpunkte: Name aus der Definition). */
export const accountName = (a: AccountView): string => a.custom?.definition.name ?? PROVIDER_NAME[a.provider] ?? a.provider;

/** Meldungsteil von `Fehler: <Meldung>`. */
export function errorMessage(t: TFn, e: AccountError | null): string {
  if (!e) return t("integ-error-unknown");
  switch (e.kind) {
    case "http":
      return e.message ? `${e.status} ${e.message}` : String(e.status);
    case "timeout":
      return t("ai-acc-err-timeout", { seconds: e.seconds });
    case "unreachable":
      return t("ai-acc-err-unreachable", { url: e.url });
    case "missing-key":
      return t("ai-acc-err-missing-key");
    case "failed":
      return e.message;
    case "origin-changed":
      return t("ai-ep-err-origin");
    case "not-compatible":
      return t("ai-ep-err-not-compatible");
    case "models-not-found":
      return t("ai-ep-err-models-404", { message: e.message });
    case "no-model":
      return t("ai-ep-err-no-model");
  }
}

/** Genau einer der vier Status (INTEG-001); `pending` = „Verbinden“ geklickt, Antwort steht aus. */
export function statusText(t: TFn, account: AccountView, pending = false): string {
  const state: AccountState = pending ? "connecting" : account.state;
  switch (state) {
    case "disconnected":
      // Adresse geändert (INTEG-161 (7)): Der Zustand gilt auch ohne „Verbinden“.
      return account.key.status === "origin-changed"
        ? t("integ-status-error", { message: t("ai-ep-err-origin") })
        : t("integ-status-disconnected");
    case "connecting":
      return t("integ-status-connecting");
    case "connected":
      if (account.custom) return t("integ-status-connected-as", { account: account.custom.definition.name });
      return account.modelCount !== null
        ? t("integ-status-connected-as", { account: t("ai-acc-models", { count: account.modelCount }) })
        : t("integ-status-connected");
    case "error":
      return t("integ-status-error", { message: errorMessage(t, account.error) });
  }
}

/** „Verbinden“ nur ohne Verbindung, „Trennen“ bei Verbindung oder Fehler (Statusautomat INTEG-001). */
export function allowedActions(state: AccountState, pending = false): { connect: boolean; disconnect: boolean } {
  if (pending) return { connect: false, disconnect: false };
  return { connect: state === "disconnected", disconnect: state === "connected" || state === "error" };
}

export interface Unavailable {
  ref: ModelRef;
  /** `model` (gewähltes Modell) oder Position in der Ersatzliste. */
  role: "model" | "fallback";
  /** Wählbare Modelle desselben Anbieters aus der Live-Liste (Auswahlliste nach INTEG-160). */
  available: ModelRef[];
}

/**
 * Modelle einer Aufgabe, die in der geladenen Live-Liste ihres Anbieters fehlen (AI-010, letztes Kriterium; Regel
 * `choice::availability`: nur mit geladener Liste, sonst keine Aussage).
 */
export function unavailableModels(row: TaskRow, view: AccountsView | null): Unavailable[] {
  if (!view) return [];
  const live = (r: ModelRef) =>
    view.models.some((m) => m.live && m.provider === r.provider && m.model === r.model && m.endpoint === r.endpoint);
  const refs: { ref: ModelRef; role: "model" | "fallback" }[] = [
    ...(row.model ? [{ ref: row.model, role: "model" as const }] : []),
    ...row.fallback.map((ref) => ({ ref, role: "fallback" as const })),
  ];
  return refs
    .filter(({ ref }) => view.live[ref.provider] === true && !live(ref))
    .map(({ ref, role }) => ({
      ref,
      role,
      available: row.models
        .filter((m) => m.assignable && m.provider === ref.provider && live(m))
        .map((m) => ({ provider: m.provider, model: m.model, endpoint: m.endpoint })),
    }));
}
