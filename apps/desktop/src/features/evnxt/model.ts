// Reine Regeln der Oberfläche zu evnxt: Texte zu Fehlern und Zuständen, was vor dem Senden noch fehlt.
import type { TFn } from "../../i18n";
import type { Formatters } from "../../i18n/format";
import type { CmdError } from "../../ipc/gen/CmdError";
import type { CrawlListing } from "../../ipc/gen/CrawlListing";
import type { CrawlModeDto } from "../../ipc/gen/CrawlModeDto";
import type { CrawlPhase } from "../../ipc/gen/CrawlPhase";
import type { EvnxtConfirmation } from "../../ipc/gen/EvnxtConfirmation";
import type { EvnxtFinding } from "../../ipc/gen/EvnxtFinding";
import type { EvnxtNotSendable } from "../../ipc/gen/EvnxtNotSendable";
import type { EvnxtPhase } from "../../ipc/gen/EvnxtPhase";
import type { EvnxtQuotaDto } from "../../ipc/gen/EvnxtQuotaDto";
import type { EvnxtSendDto } from "../../ipc/gen/EvnxtSendDto";
import type { EvnxtSendPreview } from "../../ipc/gen/EvnxtSendPreview";
import type { EvnxtUploadDto } from "../../ipc/gen/EvnxtUploadDto";
import type { EvnxtWebsiteDto } from "../../ipc/gen/EvnxtWebsiteDto";

export const PHASES = ["preflight", "copy", "checksum", "announce", "transfer", "complete"] as const satisfies readonly EvnxtPhase[];

export const NOT_SENDABLE = [
  "listMode", "noStartUrl", "running", "paused", "incomplete", "failed", "occupied", "sourceNotStored", "noHtmlPages", "headersNotStored",
] as const satisfies readonly EvnxtNotSendable[];

/** Codes aus der Schnittstelle EV-04 mit eigenem Text (`err-evnxt-<code>`); alles andere zeigt den allgemeinen Text. */
export const ERROR_CODES = [
  "not_connected", "invalid_key", "secret_store", "invalid_address", "network_settings", "timeout", "connection_failed", "redirect_refused",
  "unexpected_response", "service_unavailable", "rejected",
  "unauthenticated", "key_revoked", "insufficient_scope", "quota_exhausted", "rate_limit_exceeded", "validation_failed", "not_available",
  "invalid_state", "temporarily_unavailable", "not_found", "too_large", "already_exists", "unsupported_file", "source_not_stored",
  "crawl_not_finished", "domain_mismatch", "idempotency_mismatch", "part_checksum_mismatch", "parts_missing", "checksum_mismatch", "already_completed",
  "consent_missing", "confirmation_missing", "already_sending", "account_busy", "nothing_to_resume", "other_account", "website_unknown", "file_busy", "disk_full",
  "synced_folder", "secret_unreadable", "secrets_found", "copy_failed", "copy_lost", "storage_error", "internal_error",
  "no_pages", "website_not_public", "processing_failed",
  "consent_outdated", "no_report", "report_address_refused",
] as const;

/** Gründe des Dienstes bei `failed` (Abschnitt F). */
export const FAIL_REASONS = [
  "source_not_stored", "domain_mismatch", "crawl_not_finished", "unsupported_file", "too_large", "checksum_mismatch", "no_pages", "website_not_public",
  "processing_failed",
] as const;

const includes = <T extends string>(list: readonly T[], value: unknown): value is T => (list as readonly unknown[]).includes(value);
const kebab = (code: string) => code.replaceAll("_", "-");
const text = (value: unknown): string => (typeof value === "string" ? value.trim() : "");

/** Text zu einem Code; fehlende Angaben lassen den Satz ohne sie stehen. */
export function codeText(t: TFn, f: Formatters, code: string | null | undefined, args: Record<string, unknown> = {}): string {
  if (code == null) return t("evnxt-interrupted");
  if (!includes(ERROR_CODES, code)) return t("err-evnxt-unknown");
  if ((code === "source_not_stored" || code === "crawl_not_finished") && includes(NOT_SENDABLE, args.reason)) return t(`evnxt-not-${args.reason}`);
  if (code === "rejected") {
    const message = text(args.message);
    return message ? t("err-evnxt-rejected", { message }) : t("err-evnxt-rejected-plain");
  }
  if (code === "processing_failed") {
    const message = args.reason != null && !includes(FAIL_REASONS, args.reason) ? text(args.message) : "";
    return message ? t("evnxt-reason-other", { message }) : t("err-evnxt-processing-failed");
  }
  const bytes = (v: unknown) => (typeof v === "number" ? f.bytes(v) : "");
  if (code === "quota_exhausted") {
    const date = dateOf(f, args.renewsAt);
    return date ? t("err-evnxt-quota-exhausted-renews", { date }) : t("err-evnxt-quota-exhausted");
  }
  if (code === "timeout" && typeof args.seconds === "number") return t("err-evnxt-timeout-seconds", { seconds: args.seconds });
  if (code === "disk_full" && typeof args.needed === "number") return t("err-evnxt-disk-full-sizes", { needed: bytes(args.needed), free: bytes(args.free) });
  if (code === "too_large" && typeof args.limit === "number" && typeof args.size === "number") return t("err-evnxt-too-large-sizes", { size: bytes(args.size), limit: bytes(args.limit) });
  if (code === "secret_unreadable" && text(args.integration)) return t("err-evnxt-secret-unreadable-name", { name: text(args.integration) });
  if (code === "already_sending" && text(args.website)) return t("err-evnxt-already-sending-to", { website: text(args.website) });
  if (code === "synced_folder" && text(args.service)) return t("err-evnxt-synced-folder-name", { name: text(args.service) });
  return t(`err-evnxt-${kebab(code)}`);
}

/** Text zu einem Fehler der Befehle `evnxt.*`. */
export function errorText(t: TFn, f: Formatters, error: CmdError): string {
  const args = error.args as Record<string, unknown>;
  if (error.code === "Cancelled") return t("evnxt-cancelled");
  if (typeof args.code === "string") return codeText(t, f, args.code, args);
  if (error.messageKey === "err-evnxt-key-required") return t("err-evnxt-key-required");
  if (error.messageKey === "err-evnxt-cloud-crawl-mode") return t("err-evnxt-cloud-crawl-mode");
  return t("err-evnxt-unknown");
}

/** Die Meldung des Dienstes gehört bei `validation_failed` in die Einzelheiten (Abschnitt F, F7). */
export const errorDetail = (error: CmdError): string => (error.args.code === "validation_failed" ? text(error.args.message) : "");

/** Fehler, bei denen ein neuer Schlüssel hilft. */
export const needsAccount = (error: CmdError | null | undefined): boolean =>
  includes(["not_connected", "invalid_key", "unauthenticated", "key_revoked", "insufficient_scope", "secret_store", "other_account"] as const, error?.args.code);

export const findingsOf = (error: CmdError | null | undefined): EvnxtFinding[] =>
  error?.args.code === "secrets_found" && Array.isArray(error.args.findings) ? (error.args.findings as unknown as EvnxtFinding[]) : [];

export function findingText(t: TFn, f: Formatters, finding: EvnxtFinding): string {
  const place = { place: `${finding.table}.${finding.column}`, count: f.integer(finding.count) };
  const { kind } = finding;
  if (kind !== "siteCookie" && finding.label) return t(`evnxt-finding-${kind}-name`, { ...place, name: finding.label });
  return t(`evnxt-finding-${finding.kind}`, place);
}

export function dateOf(f: Formatters, value: unknown): string {
  if (typeof value !== "string" || Number.isNaN(Date.parse(value))) return "";
  return f.date(value);
}
export function dateTimeOf(f: Formatters, value: unknown): string {
  if (typeof value !== "string" || Number.isNaN(Date.parse(value))) return "";
  return f.dateTime(value);
}

/** Heute reicht die Uhrzeit. */
export function soonOf(f: Formatters, value: unknown): string {
  const full = dateTimeOf(f, value);
  return full && f.date(value as string) === f.date(new Date()) ? f.time(value as string) : full;
}

export const websiteName = (w: Pick<EvnxtWebsiteDto, "name" | "domain">): string => w.name?.trim() || w.domain;
/** Name und Domain; ohne eigenen Namen steht die Domain nur einmal da. */
export const websiteLabel = (w: Pick<EvnxtWebsiteDto, "name" | "domain">): string => (websiteName(w) === w.domain ? w.domain : `${websiteName(w)} (${w.domain})`);

/** Kontingent einer Website, wie der Dienst es meldet (CLOUD-003); die App rechnet nichts aus. */
export function quotaText(t: TFn, f: Formatters, quota: EvnxtQuotaDto | null | undefined): string {
  if (!quota || (quota.used == null && quota.limit == null)) return t("evnxt-quota-none");
  const name = quota.unit === "uploads_per_month" ? t("evnxt-unit-uploads-per-month") : quota.unit;
  const unit = name ? ` (${name})` : "";
  const used = quota.used == null ? "" : f.integer(quota.used);
  const limit = quota.limit == null ? "" : f.integer(quota.limit);
  const amount = used && limit ? t("evnxt-quota-both", { used, limit, unit }) : used ? t("evnxt-quota-used", { used, unit }) : t("evnxt-quota-limit", { limit, unit });
  const date = dateOf(f, quota.renewsAt);
  return [amount.trim(), date ? t("evnxt-quota-renews", { date }) : ""].filter(Boolean).join(" ");
}

/** evnxt wertet nur gecrawlte URLs aus; gefundene stehen daneben, wenn es mehr sind (Kapitel 12, F2, „Anzeige“). */
export const urlCount = (t: TFn, f: Formatters, p: Pick<EvnxtSendPreview, "urls" | "urlsCrawled">): string =>
  p.urls === p.urlsCrawled ? f.integer(p.urls) : t("evnxt-crawl-urls-both", { crawled: f.integer(p.urlsCrawled), found: f.integer(p.urls) });

/** Was vor dem Senden noch fehlt; leer = der Hauptknopf ist aktiv. */
export type Blocker = "notSendable" | "noAccount" | "cannotSend" | "noWebsite" | "chooseWebsite" | "websiteLocked" | "quota" | "consent" | "confirm";

export function sendBlockers(preview: EvnxtSendPreview, websiteId: string | null, confirmed: ReadonlySet<EvnxtConfirmation>): Blocker[] {
  if (preview.notSendable) return ["notSendable"];
  if (preview.accountError || !preview.account) return ["noAccount"];
  const out: Blocker[] = [];
  if (!preview.account.canSend) out.push("cannotSend");
  const chosen = preview.websites.find((w) => w.website.id === websiteId);
  if (preview.websites.length === 0) out.push("noWebsite");
  else if (!chosen) out.push(preview.websites.some((w) => w.website.uploadsAllowed) ? "chooseWebsite" : "websiteLocked");
  else if (!chosen.website.uploadsAllowed) out.push("websiteLocked");
  else if (chosen.quotaBlocked) out.push("quota");
  if (!preview.consentGranted) out.push("consent");
  if (preview.confirmations.some((c) => !confirmed.has(c))) out.push("confirm");
  return out;
}

/** Vorauswahl: die gewünschte Website, sonst die des Kerns; nie eine, an die nicht gesendet werden darf. */
export function initialWebsite(preview: EvnxtSendPreview, wanted: string | undefined): string | null {
  const allowed = (id: string | null | undefined) => preview.websites.some((w) => w.website.id === id && w.website.uploadsAllowed);
  if (allowed(wanted)) return wanted as string;
  if (allowed(preview.preselected)) return preview.preselected as string;
  return preview.websites.find((w) => w.website.uploadsAllowed)?.website.id ?? null;
}

/** Warum sich ein Crawl nicht senden lässt, soweit es ohne Prüfung der Datei bekannt ist; `null` = öffnen und prüfen. */
export function crawlBlocker(crawl: { phase: CrawlPhase; mode: CrawlModeDto } | null | undefined): EvnxtNotSendable | "noCrawl" | null {
  if (!crawl || crawl.phase === "idle") return "noCrawl";
  if (crawl.mode === "list") return "listMode";
  if (crawl.mode !== "spider") return "noStartUrl";
  return crawl.phase === "completed" ? null : crawl.phase;
}

/** Schlüssel des Grunds, warum „An die Cloud senden…“ für die Auswahl nicht geht; `null` = möglich. */
export function selectionReason(rows: readonly CrawlListing[], canSend: boolean): string | null {
  if (rows.length !== 1) return "evnxt-select-one";
  if (!canSend) return "err-evnxt-insufficient-scope";
  const reason = crawlBlocker(rows[0]!.crawl);
  return reason ? `evnxt-not-${reason}` : null;
}

/** Stände, zu denen in evnxt etwas liegt. */
export const inService = (u: EvnxtUploadDto): boolean => ["transferred", "processing", "ready"].includes(u.standing) || u.hasReport || u.hasPreviousReport;

export const standingText = (t: TFn, u: Pick<EvnxtUploadDto, "standing">): string => t(`evnxt-standing-${u.standing}`);

/** Grund zu einem gescheiterten oder ausstehenden Upload; leer = nichts zu sagen. */
export function uploadReason(t: TFn, f: Formatters, u: EvnxtUploadDto): string {
  if (u.pending) return codeText(t, f, u.pending.errorCode);
  if (u.standing !== "failed") return "";
  if (u.reason == null) return t("err-evnxt-unknown");
  if (includes(FAIL_REASONS, u.reason)) return t(`evnxt-reason-${kebab(u.reason)}`);
  const message = text(u.message);
  return message ? t("evnxt-reason-other", { message }) : t("err-evnxt-processing-failed");
}

/** Anteil der Übertragung in Prozent; `null`, solange die Gesamtgröße fehlt. */
export function percent(send: Pick<EvnxtSendDto, "doneBytes" | "totalBytes">): number | null {
  if (!send.totalBytes) return null;
  return Math.min(100, Math.floor((send.doneBytes / send.totalBytes) * 100));
}

export const isActive = (s: EvnxtSendDto): boolean => s.state === "running" || s.state === "halted";
/** Zuerst, was eine Antwort braucht, dann Angehaltenes, dann Laufendes; Wartendes zuletzt. */
export function byUrgency(sends: readonly EvnxtSendDto[]): EvnxtSendDto[] {
  const rank = (s: EvnxtSendDto) => (s.question.length > 0 ? 0 : s.state === "halted" || s.halted ? 1 : s.waiting ? 3 : 2);
  return sends.filter(isActive).sort((a, b) => rank(a) - rank(b));
}

const host = (url: string): string => {
  try { return new URL(url.includes("://") ? url : `https://${url}`).hostname.toLowerCase().replace(/^www\./, ""); } catch { return ""; }
};
/** Zuordnung nach CLOUD-010 (gleich oder Subdomain, ohne `www.`); hier nur ein Hinweis, verbindlich prüft der Kern beim Senden. */
export function matchesDomain(startUrl: string, domain: string): boolean {
  const a = host(startUrl), b = host(domain);
  return !!a && !!b && (a === b || a.endsWith(`.${b}`));
}
/** Passende Website mit der längsten Domain. */
export function bestWebsite(websites: readonly EvnxtWebsiteDto[], startUrl: string | null): string | null {
  const fits = websites.filter((w) => startUrl && matchesDomain(startUrl, w.domain)).sort((a, b) => b.domain.length - a.domain.length);
  return fits[0]?.id ?? null;
}
