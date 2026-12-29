// Generiert von scripts/gen-ipc.mjs aus src/ipc/commands.json – nicht von Hand ändern (npm run gen:ipc).
import type { AiCostSnapshot } from "./gen/AiCostSnapshot";
import type { AiRunArgs } from "./gen/AiRunArgs";
import type { JsonValue } from "./gen/serde_json/JsonValue";
import type { OpHandle } from "./gen/OpHandle";
import { client } from "./client";

export const ai = {
  /** `ai.accountsList` */
  accountsList: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.accountsList", undefined, signal),
  /** `ai.accountsTest` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  accountsTest: (args: JsonValue, signal?: AbortSignal) => client.invoke<OpHandle>("ai.accountsTest", args, signal),
  /** `ai.settingsGet` */
  settingsGet: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.settingsGet", undefined, signal),
  /** `ai.settingsSet` */
  settingsSet: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.settingsSet", args, signal),
  /** `ai.costEstimate` */
  costEstimate: (args: AiRunArgs, signal?: AbortSignal) => client.invoke<JsonValue>("ai.costEstimate", args, signal),
  /** `ai.costBudget` */
  costBudget: (signal?: AbortSignal) => client.invoke<AiCostSnapshot>("ai.costBudget", undefined, signal),
  /** `ai.costLog` */
  costLog: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.costLog", args, signal),
  /** `ai.cacheImport` */
  cacheImport: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.cacheImport", args, signal),
  /** `ai.cacheClear` */
  cacheClear: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.cacheClear", args, signal),
  /** `ai.consentStatus` */
  consentStatus: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.consentStatus", undefined, signal),
  /** `ai.consentGrant` */
  consentGrant: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.consentGrant", args, signal),
  /** `ai.decisionsRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  decisionsRun: (args: AiRunArgs, signal?: AbortSignal) => client.invoke<OpHandle>("ai.decisionsRun", args, signal),
  /** `ai.questionsList` */
  questionsList: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsList", undefined, signal),
  /** `ai.testerRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  testerRun: (args: JsonValue, signal?: AbortSignal) => client.invoke<OpHandle>("ai.testerRun", args, signal),
  /** `ai.suggestRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  suggestRun: (args: AiRunArgs, signal?: AbortSignal) => client.invoke<OpHandle>("ai.suggestRun", args, signal),
  /** `ai.redirectsRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  redirectsRun: (args: AiRunArgs, signal?: AbortSignal) => client.invoke<OpHandle>("ai.redirectsRun", args, signal),
  /** `ai.linksRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  linksRun: (args: AiRunArgs, signal?: AbortSignal) => client.invoke<OpHandle>("ai.linksRun", args, signal),
  /** `ai.askRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  askRun: (args: JsonValue, signal?: AbortSignal) => client.invoke<OpHandle>("ai.askRun", args, signal),
  /** `ai.auditRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  auditRun: (args: JsonValue, signal?: AbortSignal) => client.invoke<OpHandle>("ai.auditRun", args, signal),
  /** `ai.promptsList` */
  promptsList: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.promptsList", undefined, signal),
  /** `ai.semanticRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  semanticRun: (args: AiRunArgs, signal?: AbortSignal) => client.invoke<OpHandle>("ai.semanticRun", args, signal),
  /** `ai.searchRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  searchRun: (args: AiRunArgs, signal?: AbortSignal) => client.invoke<OpHandle>("ai.searchRun", args, signal),
  /** `ai.runStatus` */
  runStatus: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.runStatus", undefined, signal),
  /** `ai.suggestPlan` */
  suggestPlan: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.suggestPlan", args, signal),
  /** `ai.suggestDetail` */
  suggestDetail: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.suggestDetail", args, signal),
  /** `ai.suggestReview` */
  suggestReview: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.suggestReview", args, signal),
  /** `ai.suggestCheck` */
  suggestCheck: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.suggestCheck", args, signal),
  /** `ai.suggestRecheck` */
  suggestRecheck: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.suggestRecheck", undefined, signal),
  /** `ai.suggestFocusImport` */
  suggestFocusImport: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.suggestFocusImport", args, signal),
  /** `ai.suggestImage` */
  suggestImage: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.suggestImage", args, signal),
  /** `ai.suggestImplementation` */
  suggestImplementation: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.suggestImplementation", args, signal),
  /** `ai.semanticStatus` */
  semanticStatus: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.semanticStatus", undefined, signal),
  /** `ai.semanticSelect` */
  semanticSelect: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.semanticSelect", args, signal),
  /** `ai.semanticSearch` */
  semanticSearch: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.semanticSearch", args, signal),
  /** `ai.redirectsPlan` */
  redirectsPlan: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.redirectsPlan", args, signal),
  /** `ai.redirectsList` */
  redirectsList: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.redirectsList", args, signal),
  /** `ai.redirectsSet` */
  redirectsSet: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.redirectsSet", args, signal),
  /** `ai.redirectsCheck` */
  redirectsCheck: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.redirectsCheck", args, signal),
  /** `ai.redirectsExport` */
  redirectsExport: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.redirectsExport", args, signal),
  /** `ai.auditPlan` */
  auditPlan: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.auditPlan", args, signal),
  /** `ai.auditGet` */
  auditGet: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.auditGet", args, signal),
  /** `ai.auditExport` */
  auditExport: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.auditExport", args, signal),
  /** `ai.questionsSave` */
  questionsSave: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsSave", args, signal),
  /** `ai.questionsActivate` */
  questionsActivate: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsActivate", args, signal),
  /** `ai.questionsRouting` */
  questionsRouting: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsRouting", args, signal),
  /** `ai.questionsCopy` */
  questionsCopy: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsCopy", args, signal),
  /** `ai.questionsEditCopy` */
  questionsEditCopy: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsEditCopy", args, signal),
  /** `ai.questionsDelete` */
  questionsDelete: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsDelete", args, signal),
  /** `ai.questionsImport` */
  questionsImport: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsImport", args, signal),
  /** `ai.questionsExport` */
  questionsExport: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsExport", args, signal),
  /** `ai.questionsDiff` */
  questionsDiff: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.questionsDiff", args, signal),
  /** `ai.promptsCheck` */
  promptsCheck: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.promptsCheck", args, signal),
  /** `ai.promptsRun` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  promptsRun: (args: AiRunArgs, signal?: AbortSignal) => client.invoke<OpHandle>("ai.promptsRun", args, signal),
  /** `ai.promptsLibrary` */
  promptsLibrary: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.promptsLibrary", args, signal),
  /** `ai.promptsTest` – lang laufend: liefert sofort `OpHandle`, Ergebnis (JsonValue) über `Tick.ops[].result`. */
  promptsTest: (args: JsonValue, signal?: AbortSignal) => client.invoke<OpHandle>("ai.promptsTest", args, signal),
  /** `ai.askSchema` */
  askSchema: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.askSchema", undefined, signal),
  /** `ai.askPlan` */
  askPlan: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.askPlan", args, signal),
  /** `ai.askExecute` */
  askExecute: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.askExecute", args, signal),
  /** `ai.askRows` */
  askRows: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.askRows", args, signal),
  /** `ai.askFilter` */
  askFilter: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.askFilter", args, signal),
  /** `ai.askQueries` */
  askQueries: (signal?: AbortSignal) => client.invoke<JsonValue>("ai.askQueries", undefined, signal),
  /** `ai.askSave` */
  askSave: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.askSave", args, signal),
  /** `ai.askDelete` */
  askDelete: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.askDelete", args, signal),
  /** `ai.linksPlan` */
  linksPlan: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.linksPlan", args, signal),
  /** `ai.linksList` */
  linksList: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.linksList", args, signal),
  /** `ai.linksSet` */
  linksSet: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.linksSet", args, signal),
  /** `ai.linksReview` */
  linksReview: (args: JsonValue, signal?: AbortSignal) => client.invoke<JsonValue>("ai.linksReview", args, signal),
} as const;
