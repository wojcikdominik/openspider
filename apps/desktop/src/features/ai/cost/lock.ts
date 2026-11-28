// M4-N01 C3: Deaktivierter Zustand der KI-Aktionen von U01 für den Crawl des Fensters (08 AI-020). Zwei Gründe:
// – fremder Writer (Besitzer `cli` bzw. `mcp-stdio` mit aktuellem Heartbeat, die App darf den Crawl nicht steuern): Hinweis aus
//   AGENT-020 „gestartet von <cli|mcp-stdio> (PID <n>) – Steuerung nur dort“;
// – unterbrochener Crawl (abgeleiteter Zustand „Unterbrochen“, CRAWL-125): „Crawl ist unterbrochen – zuerst fortsetzen oder
//   stoppen“ (Nachtrag 26.11.2026 „Kein KI-Lauf auf einem unterbrochenen Crawl“).
// Die Texte sind dieselben wie bei der Ablehnung des Kerns (`features/ai/run`, Schlüssel `ai-run-foreign`/`ai-run-interrupted`).
import type { TFn } from "../../../i18n";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { useSession } from "../../../state/session";

export type AiCrawlLock = { reason: "foreign"; kind: string; pid: string } | { reason: "interrupted" };

/** Kanonischer Name des Besitzers wie in `owner_kind` der Crawl-Datei (AGENT-020). */
function ownerKind(kind: string): string {
  return kind === "mcp" ? "mcp-stdio" : kind;
}

/** Sperre der KI-Aktionen für `crawl`; `null` = bedienbar (kein Crawl, eigener Crawl, pausiert oder beendet). */
export function aiCrawlLock(crawl: Pick<CrawlStatus, "phase" | "owner"> | null | undefined): AiCrawlLock | null {
  if (!crawl || crawl.phase === "idle") return null;
  // Fremd geführt: anderer Prozess mit frischem Heartbeat, den die App nicht steuern darf (CrawlOwner, F-14). Ein eigener,
  // nur gelesener Crawl (`app`, ohne Heartbeat) ist nicht gesperrt.
  if (crawl.owner.live && !crawl.owner.controllable && crawl.owner.kind !== "app") {
    return { reason: "foreign", kind: ownerKind(crawl.owner.kind), pid: crawl.owner.pid == null ? "" : String(crawl.owner.pid) };
  }
  if (crawl.phase === "incomplete") return { reason: "interrupted" };
  return null;
}

/** Sperre für den Crawl des Fensters (Sitzung). */
export function useAiCrawlLock(): AiCrawlLock | null {
  const crawl = useSession((s) => s.crawl);
  return aiCrawlLock(crawl);
}

/** Sperre zum Zeitpunkt des Aufrufs (für die Bestätigungsregeln vor einem Lauf). */
export function currentAiCrawlLock(): AiCrawlLock | null {
  return aiCrawlLock(useSession.getState().crawl);
}

/** Hinweis zur Sperre in der UI-Sprache. */
export function lockHint(t: TFn, lock: AiCrawlLock): string {
  return lock.reason === "foreign" ? t("ai-run-foreign", { kind: lock.kind, pid: lock.pid }) : t("ai-run-interrupted");
}
