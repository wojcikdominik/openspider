// Generiert von scripts/gen-ipc.mjs aus src/ipc/commands.json – nicht von Hand ändern (npm run gen:ipc).
import type { EvnxtAnswerArgs } from "./gen/EvnxtAnswerArgs";
import type { EvnxtCloudCrawlArgs } from "./gen/EvnxtCloudCrawlArgs";
import type { EvnxtCloudCrawlPreview } from "./gen/EvnxtCloudCrawlPreview";
import type { EvnxtConnectArgs } from "./gen/EvnxtConnectArgs";
import type { EvnxtConsentArgs } from "./gen/EvnxtConsentArgs";
import type { EvnxtConsentStatus } from "./gen/EvnxtConsentStatus";
import type { EvnxtCrawlArgs } from "./gen/EvnxtCrawlArgs";
import type { EvnxtDiscardArgs } from "./gen/EvnxtDiscardArgs";
import type { EvnxtDiscardResult } from "./gen/EvnxtDiscardResult";
import type { EvnxtReportArgs } from "./gen/EvnxtReportArgs";
import type { EvnxtResumeArgs } from "./gen/EvnxtResumeArgs";
import type { EvnxtSendArgs } from "./gen/EvnxtSendArgs";
import type { EvnxtSendDto } from "./gen/EvnxtSendDto";
import type { EvnxtSendPreview } from "./gen/EvnxtSendPreview";
import type { EvnxtStatus } from "./gen/EvnxtStatus";
import type { EvnxtUploadDto } from "./gen/EvnxtUploadDto";
import { client } from "./client";

export const evnxt = {
  /** `evnxt.status` */
  status: (signal?: AbortSignal) => client.invoke<EvnxtStatus>("evnxt.status", undefined, signal),
  /** `evnxt.connect` */
  connect: (args: EvnxtConnectArgs, signal?: AbortSignal) => client.invoke<EvnxtStatus>("evnxt.connect", args, signal),
  /** `evnxt.disconnect` */
  disconnect: (signal?: AbortSignal) => client.invoke<void>("evnxt.disconnect", undefined, signal),
  /** `evnxt.refresh` */
  refresh: (signal?: AbortSignal) => client.invoke<EvnxtStatus>("evnxt.refresh", undefined, signal),
  /** `evnxt.openService` */
  openService: (signal?: AbortSignal) => client.invoke<void>("evnxt.openService", undefined, signal),
  /** `evnxt.consentStatus` */
  consentStatus: (signal?: AbortSignal) => client.invoke<EvnxtConsentStatus>("evnxt.consentStatus", undefined, signal),
  /** `evnxt.consentGrant` */
  consentGrant: (args: EvnxtConsentArgs, signal?: AbortSignal) => client.invoke<void>("evnxt.consentGrant", args, signal),
  /** `evnxt.consentWithdraw` */
  consentWithdraw: (signal?: AbortSignal) => client.invoke<void>("evnxt.consentWithdraw", undefined, signal),
  /** `evnxt.prepare` */
  prepare: (args: EvnxtCrawlArgs, signal?: AbortSignal) => client.invoke<EvnxtSendPreview>("evnxt.prepare", args, signal),
  /** `evnxt.send` */
  send: (args: EvnxtSendArgs, signal?: AbortSignal) => client.invoke<EvnxtSendDto>("evnxt.send", args, signal),
  /** `evnxt.resume` */
  resume: (args: EvnxtResumeArgs, signal?: AbortSignal) => client.invoke<EvnxtSendDto>("evnxt.resume", args, signal),
  /** `evnxt.cancel` */
  cancel: (args: EvnxtCrawlArgs, signal?: AbortSignal) => client.invoke<void>("evnxt.cancel", args, signal),
  /** `evnxt.retryNow` */
  retryNow: (args: EvnxtCrawlArgs, signal?: AbortSignal) => client.invoke<void>("evnxt.retryNow", args, signal),
  /** `evnxt.answer` */
  answer: (args: EvnxtAnswerArgs, signal?: AbortSignal) => client.invoke<void>("evnxt.answer", args, signal),
  /** `evnxt.discard` */
  discard: (args: EvnxtDiscardArgs, signal?: AbortSignal) => client.invoke<EvnxtDiscardResult>("evnxt.discard", args, signal),
  /** `evnxt.sends` */
  sends: (signal?: AbortSignal) => client.invoke<EvnxtSendDto[]>("evnxt.sends", undefined, signal),
  /** `evnxt.uploads` */
  uploads: (signal?: AbortSignal) => client.invoke<EvnxtUploadDto[]>("evnxt.uploads", undefined, signal),
  /** `evnxt.openReport` */
  openReport: (args: EvnxtReportArgs, signal?: AbortSignal) => client.invoke<void>("evnxt.openReport", args, signal),
  /** `evnxt.cloudCrawlPreview` */
  cloudCrawlPreview: (args: EvnxtCloudCrawlArgs, signal?: AbortSignal) => client.invoke<EvnxtCloudCrawlPreview>("evnxt.cloudCrawlPreview", args, signal),
} as const;
