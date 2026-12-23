// Mock-Kern für die Tests der Oberfläche zu evnxt: beantwortet `evnxt.*` aus einem kleinen Zustand und schickt Ticks.
import type { CmdError } from "../../../ipc/gen/CmdError";
import type { EvnxtCloudCrawlPreview } from "../../../ipc/gen/EvnxtCloudCrawlPreview";
import type { EvnxtConsentStatus } from "../../../ipc/gen/EvnxtConsentStatus";
import type { EvnxtSendArgs } from "../../../ipc/gen/EvnxtSendArgs";
import type { EvnxtSendDto } from "../../../ipc/gen/EvnxtSendDto";
import type { EvnxtSendPreview } from "../../../ipc/gen/EvnxtSendPreview";
import type { EvnxtStatus } from "../../../ipc/gen/EvnxtStatus";
import type { EvnxtUploadDto } from "../../../ipc/gen/EvnxtUploadDto";
import type { EvnxtWebsiteDto } from "../../../ipc/gen/EvnxtWebsiteDto";
import { IpcError } from "../../../ipc/errors";
import type { MockCore } from "../../../ipc/transport/mock";
import { applyEvnxtTick, useEvnxt } from "../store";

export const CRAWL = "crawl-1";
export const DISCONNECTED: EvnxtStatus = { state: "disconnected", account: null, websites: null, error: null, sessionOnly: false };
export const site = (id: string, domain: string, over: Partial<EvnxtWebsiteDto> = {}): EvnxtWebsiteDto => ({
  id, domain, name: `Website ${domain}`, uploadsAllowed: true, quota: { used: 3, limit: 100, unit: "uploads_per_month", renewsAt: "2027-01-01T00:00:00Z" }, ...over,
});
export const SITES = [site("35", "example.org"), site("36", "shop.example.org", { name: null })];
export const CONNECTED: EvnxtStatus = {
  state: "connected", account: { id: "7", name: "Muster GmbH", scopes: ["crawl:read", "crawl:write"], canSend: true }, websites: SITES, error: null, sessionOnly: false,
};
export const CONSENT: EvnxtConsentStatus = {
  accountId: "7", contentVersion: 2, granted: true, ownConsentTasks: [],
  dataKinds: ["pages", "links", "canonicals", "sitemaps", "robotsFiles", "pageSource", "responseHeaders", "configuration", "crawlFacts"],
};
export const PREVIEW: EvnxtSendPreview = {
  crawlId: CRAWL, name: "Alpha", startUrl: "https://example.org/", finalUrl: null, startedAt: "2026-12-22T08:00:00Z", endedAt: "2026-12-22T08:30:00Z", urls: 1234, urlsCrawled: 1234,
  incomplete: false, sensitiveUrls: 0, estimatedBytes: 12_300_000, notSendable: null, offersRestart: false, confirmations: [], account: CONNECTED.account ?? null,
  maxBytes: 2_000_000_000, websites: SITES.map((website) => ({ website, quotaBlocked: false })), preselected: "35", consentGranted: true, accountError: null,
};
export const send = (over: Partial<EvnxtSendDto> = {}): EvnxtSendDto => ({
  crawlId: CRAWL, websiteId: "35", state: "running", phase: "transfer", doneBytes: 25_000_000, totalBytes: 100_000_000, halted: null, waiting: false, question: [], error: null, ...over,
});
export const upload = (over: Partial<EvnxtUploadDto> = {}): EvnxtUploadDto => ({
  crawlId: CRAWL, standing: "ready", accountName: "Muster GmbH", ownAccount: true, websiteId: "35", websiteDomain: "example.org", sentAt: "2026-12-22T09:00:00Z",
  updatedAt: "2026-12-22T09:10:00Z", reason: null, message: null, detail: null, canResume: false, canDiscard: false, hasReport: true, hasPreviousReport: false, pending: null, ...over,
});
export const evnxtError = (code: string, args: Record<string, unknown> = {}, over: Partial<CmdError> = {}): CmdError => ({
  code: "Io", messageKey: `err-evnxt-${code.replaceAll("_", "-")}`, args: { code, ...args } as CmdError["args"], retryable: false, ...over,
});
export const CLOUD_PREVIEW: EvnxtCloudCrawlPreview = {
  changes: [
    { path: "extraction.store_html", from: false, to: true }, { path: "extraction.http_headers", from: false, to: true }, { path: "http.retries_5xx", from: 0, to: 2 },
  ],
  robotsNotRespected: false, startUrl: null, scope: "domain",
};

export interface EvnxtFixture {
  status: EvnxtStatus;
  consent: EvnxtConsentStatus;
  uploads: EvnxtUploadDto[];
  sends: EvnxtSendDto[];
  preview: EvnxtSendPreview;
  cloud: EvnxtCloudCrawlPreview;
  /** Antwort auf den nächsten Aufruf eines Befehls ist dieser Fehler. */
  fail: Record<string, CmdError>;
  calls(cmd: string): unknown[];
  /** Neuer Stand vom Kern. */
  tick(): void;
}

export function installEvnxt(core: MockCore, over: Partial<EvnxtFixture> = {}): EvnxtFixture {
  let version = useEvnxt.getState().version + 1;
  const fx: EvnxtFixture = {
    status: CONNECTED, consent: CONSENT, uploads: [], sends: [], preview: PREVIEW, cloud: CLOUD_PREVIEW, fail: {}, ...over,
    calls: (cmd) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args),
    tick: () => applyEvnxtTick({ version: ++version, sends: structuredClone(fx.sends) }),
  };
  const on = (cmd: string, answer: (args: never) => unknown) => core.handlers.set(cmd, (args) => {
    const error = fx.fail[cmd];
    if (error) { delete fx.fail[cmd]; throw new IpcError(error); }
    return structuredClone(answer(args as never)) ?? null;
  });
  on("evnxt.status", () => fx.status);
  on("evnxt.refresh", () => (fx.status = { ...fx.status, websites: fx.status.websites ?? SITES }));
  on("evnxt.connect", () => (fx.status = CONNECTED));
  on("evnxt.disconnect", () => { fx.status = DISCONNECTED; fx.sends = []; });
  on("evnxt.consentStatus", () => fx.consent);
  on("evnxt.consentGrant", () => { fx.consent = { ...fx.consent, granted: true }; });
  on("evnxt.consentWithdraw", () => { fx.consent = { ...fx.consent, granted: false }; });
  on("evnxt.uploads", () => fx.uploads);
  on("evnxt.sends", () => fx.sends);
  on("evnxt.prepare", () => fx.preview);
  on("evnxt.send", (a: EvnxtSendArgs) => { fx.sends = [send({ crawlId: a.crawlId, websiteId: a.websiteId, phase: "preflight", doneBytes: 0, totalBytes: null })]; return fx.sends[0]; });
  on("evnxt.resume", (a: { crawlId: string; websiteId: string }) => { fx.sends = [send({ crawlId: a.crawlId, websiteId: a.websiteId })]; return fx.sends[0]; });
  on("evnxt.discard", () => ({ alreadyTransferred: false }));
  on("evnxt.cloudCrawlPreview", () => fx.cloud);
  for (const cmd of ["evnxt.cancel", "evnxt.retryNow", "evnxt.answer", "evnxt.openReport", "evnxt.openService"]) on(cmd, () => null);
  return fx;
}
