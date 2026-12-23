import "./../settings/ai.css";
// Gemeinsamer Dialog „Kostenvoranschlag“ (AI-012, Architekten-Entscheidung 13.10.2026): genau ein Dialog für alle bezahlten
// APIs. M4-U01 liefert den Abschnitt „KI“; M5-U01 meldet den Abschnitt „DataForSEO“ über `registerEstimateSection` an, der Kern
// hängt ihn mit `CostEstimateView::with_section` an. Darunter die gemeinsame Summenzeile sowie Crawl-Budget, Verbrauch und
// Rest aus dem `BudgetLedger` (AI-013). „Starten“ gibt alle Bereiche frei; ohne Klick sendet der Lauf keinen KI-Request
// (Einträge `Pending (confirmation)`, Ausführung D01).
import type { FC } from "react";
import { create } from "zustand";
import { useFormat, useT } from "../../../i18n";
import { Dialog, DialogFooter } from "../../../ui/primitives";
import { aiApi, type CostEstimateView, type EstimateRow, type EstimateSection, type Totals } from "../settings/api";
import type { AiRunArgs } from "../../../ipc/gen/AiRunArgs";
import { usd } from "./format";
import { useTaskLabel } from "../prompts/api";
import { currentAiCrawlLock, lockHint, useAiCrawlLock } from "./lock";

/** Kanonische Spalten des Abschnitts „KI“ (AI-012; `Reasoning` zwischen `Model` und `Items`, Nachtrag 24.11.2026). */
export const AI_ESTIMATE_COLUMNS = [
  "Task",
  "Model",
  "Reasoning",
  "Items",
  "Cached",
  "Est. Input Tokens",
  "Est. Output Tokens",
  "Est. Cost (low/expected/high)",
  "Batch Savings",
  "Executable",
] as const;

interface EstimateState {
  view: CostEstimateView | null;
  resolve: ((start: boolean) => void) | null;
}

export const useCostEstimateDialog = create<EstimateState>(() => ({ view: null, resolve: null }));

/** Zeigt den Dialog mit `view`; `true` nach „Starten“, `false` nach „Abbrechen“ bzw. Schließen. */
export function showCostEstimate(view: CostEstimateView): Promise<boolean> {
  useCostEstimateDialog.getState().resolve?.(false);
  return new Promise((resolve) => useCostEstimateDialog.setState({ view, resolve }));
}

/**
 * Bestätigungsregel vor einem KI-Lauf (AI-012): holt den Voranschlag (`ai.costEstimate`); verlangt der Kern eine Bestätigung
 * (Schwelle oder 50 % des Restbudgets), erscheint der Dialog, sonst geht es ohne Dialog weiter.
 */
export async function requestCostConfirmation(args?: AiRunArgs): Promise<boolean> {
  // M4-N01 C3 (AI-020): für einen fremd geführten bzw. unterbrochenen Crawl keine Bestätigung (Lauf startet nicht).
  if (currentAiCrawlLock()) return false;
  const view = await aiApi.estimate(args);
  if (!view.confirmationRequired) return true;
  return showCostEstimate(view);
}

function finish(start: boolean) {
  const { resolve } = useCostEstimateDialog.getState();
  useCostEstimateDialog.setState({ view: null, resolve: null });
  resolve?.(start);
}

export interface SectionProps {
  section: EstimateSection;
}

const SECTIONS = new Map<string, { titleKey: string; Component: FC<SectionProps> }>();

/** Meldet einen weiteren Abschnitt an (M5-U01: `dataforseo`). Unbekannte Abschnitte zeigt der Dialog nicht. */
export function registerEstimateSection(id: string, titleKey: string, Component: FC<SectionProps>) {
  SECTIONS.set(id, { titleKey, Component });
}

function Money({ micro }: { micro: number | null }) {
  const fmt = useFormat();
  return <>{micro === null ? "–" : usd(micro, fmt.lang)}</>;
}

function TotalsCell({ totals }: { totals: Totals }) {
  return <><Money micro={totals.lowMicroUsd} /> / <Money micro={totals.expectedMicroUsd} /> / <Money micro={totals.highMicroUsd} /></>;
}

/** M4-U03 (K4-59 (a), AI-010): Zeile mit Tabellenpreis, dessen `verified_at` älter als 120 Tage ist (Feld des Kerns). */
const priceStale = (r: EstimateRow): boolean => (r as EstimateRow & { priceStale?: boolean }).priceStale === true;

/** Läuft ohne bekannten Preis (AI-013, Nachtrag 22.12.2026): ausführbar, aber ohne Betrag. */
const unpriced = (r: EstimateRow): boolean => r.executable && r.expectedMicroUsd === null;

function AiSection({ section }: SectionProps) {
  const t = useT();
  const fmt = useFormat();
  const taskLabel = useTaskLabel();
  const rows = section.rows as EstimateRow[];
  const stale = rows.some(priceStale);
  if (rows.length === 0) return <p className="os-hint" data-ai-estimate-empty>{t("ai-estimate-no-tasks")}</p>;
  return (
    <div className="os-ai-scroll" role="region" aria-label={t("ai-estimate-section-ai")} tabIndex={0}>
    <table className="os-ai-table" data-ai-estimate-section="ai">
      <thead>
        <tr>{AI_ESTIMATE_COLUMNS.map((c) => <th key={c} scope="col">{c}</th>)}</tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={`${r.task}|${r.model}`} data-task={r.task}>
            <td>{taskLabel(r.task)}</td>
            <td>
              {r.model}
              {priceStale(r) && <span className="os-ai-warning" data-ai-price-stale> ({t("ai-acc-price-stale")})</span>}
            </td>
            <td data-col="Reasoning">{r.reasoning ?? ""}</td>
            <td>{fmt.integer(r.items)}</td>
            <td>{fmt.integer(r.cached)}</td>
            <td>{fmt.integer(r.estInputTokens)}</td>
            <td>{fmt.integer(r.estOutputTokens)}</td>
            <td>
              {unpriced(r)
                ? <span data-ai-estimate-unknown>{t("ai-acc-price-unknown")} · {t("ai-estimate-requests", { count: r.requests ?? 0 })} · {t("ai-estimate-no-limit")}</span>
                : <><Money micro={r.lowMicroUsd} /> / <Money micro={r.expectedMicroUsd} /> / <Money micro={r.highMicroUsd} /></>}
            </td>
            <td><Money micro={r.batchSavingsMicroUsd} /></td>
            <td data-col="Executable">{r.executable ? t("ai-estimate-yes") : t("ai-estimate-no", { reason: r.reason })}
              {r.missingEndpoint && <span className="os-hint" data-ai-estimate-endpoint> {t("ai-estimate-endpoint-missing", { endpoint: r.missingEndpoint })}</span>}
            </td>
          </tr>
        ))}
      </tbody>
      <tfoot>
        <tr>
          <th scope="row" colSpan={7}>{t("ai-estimate-section-sum")}</th>
          <td><TotalsCell totals={section.totals} />{rows.some(unpriced) && ` ${t("ai-cost-unknown-suffix")}`}</td>
          <td colSpan={2} />
        </tr>
      </tfoot>
    </table>
    {stale && <p className="os-hint os-ai-warning" role="note" data-ai-estimate-stale>{t("ai-acc-estimate-stale")}</p>}
    </div>
  );
}

registerEstimateSection("ai", "ai-estimate-section-ai", AiSection);

/** Inhalt des Dialogs (ohne Rahmen, auch für Tests und die Bereichsansicht). */
export function EstimateBody({ view }: { view: CostEstimateView }) {
  const t = useT();
  const fmt = useFormat();
  const b = view.budget;
  return (
    <div className="os-ai-estimate" data-ai-estimate>
      {view.sections.map((s) => {
        const entry = SECTIONS.get(s.id);
        if (!entry) return null;
        return (
          <section key={s.id} aria-labelledby={`ai-estimate-${s.id}`} data-section={s.id}>
            <h4 id={`ai-estimate-${s.id}`} className="os-settings-heading">{t(entry.titleKey)}</h4>
            <entry.Component section={s} />
          </section>
        );
      })}
      {view.images && (
        <div role="note" data-ai-estimate-images>
          <p>{t("ai-estimate-images", { images: view.images.count, hosts: view.images.hosts, size: fmt.decimal(view.images.bytes / 1_000_000, 1) })}</p>
          {view.images.roughTokens && <p className="os-hint" data-ai-estimate-images-rough>{t("ai-estimate-images-rough")}</p>}
        </div>
      )}
      <dl className="os-ai-estimate-summary">
        <dt>{t("ai-estimate-total")}</dt>
        <dd data-ai-estimate-total><TotalsCell totals={view.totals} /> USD{view.priceUnknown && ` ${t("ai-cost-unknown-suffix")}`}</dd>
        <dt>{t("ai-estimate-budget")}</dt>
        <dd data-ai-estimate-budget>{b.budgetMicroUsd === null ? t("ai-estimate-unlimited") : `${usd(b.budgetMicroUsd, fmt.lang)} USD`}</dd>
        <dt>{t("ai-estimate-consumed")}</dt>
        <dd data-ai-estimate-consumed>{usd(b.consumedMicroUsd, fmt.lang)} USD</dd>
        <dt>{t("ai-estimate-remaining")}</dt>
        <dd data-ai-estimate-remaining>{b.remainingMicroUsd === null ? t("ai-estimate-unlimited") : `${usd(b.remainingMicroUsd, fmt.lang)} USD`}</dd>
      </dl>
      {view.priceUnknown && <p className="os-hint os-ai-warning" role="note" data-ai-estimate-unpriced>{t("ai-estimate-unpriced")}</p>}
      {view.confirmationRequired && !view.priceUnknown && (
        <p className="os-hint" data-ai-estimate-confirm>{t("ai-estimate-confirm-hint", { threshold: usd(view.thresholdMicroUsd, fmt.lang) })}</p>
      )}
      {b.halted && <p className="os-hint" data-ai-estimate-halted>{t("ai-estimate-halted")}</p>}
    </div>
  );
}

/** Rahmen des Dialogs; liegt im Host der KI-Dialoge (`./DialogHost`). */
export function CostEstimateDialog() {
  const t = useT();
  const view = useCostEstimateDialog((s) => s.view);
  const lock = useAiCrawlLock();
  return (
    <Dialog
      title={t("ai-estimate-title")}
      isOpen={view !== null}
      onOpenChange={(open) => {
        if (!open) finish(false);
      }}
      size="large"
      footer={<DialogFooter okLabel={t("ai-estimate-start")} cancelLabel={t("ai-estimate-cancel")} onOk={() => !lock && finish(true)} okDisabled={!!lock} onCancel={() => finish(false)} />}
    >
      {view && <EstimateBody view={view} />}
      {lock && <p className="os-hint" role="note" data-ai-lock={lock.reason}>{lockHint(t, lock)}</p>}
    </Dialog>
  );
}
