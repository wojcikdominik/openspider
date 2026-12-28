// Datenflusstabelle (AI-018): Spalten in der Reihenfolge des Kerns (`os_ai::policy::COLUMNS`, kanonische Namen wie im
// CSV-Export), `Stored by Provider` nach `Training Use (per provider policy)`.
import { useT, type TFn } from "../../../i18n";
import type { ConsentRowView } from "../settings/api";

/** Beschriftung eines Feldes (Kennungen aus AI-030/AI-032). */
export function fieldLabel(t: TFn, id: string): string {
  return t(`ai-field-${id.replace(/_/g, "-")}`);
}

/** Rechnet das Modell der Zeile in Ollamas Cloud (AI-006)? Dann nennt die Einwilligung sie als Empfänger. */
export const inOllamaCloud = (row: ConsentRowView): boolean => row.key.provider === "ollama" && !!row.key.origin;

/** Empfänger `Ollama Cloud (<Host> via <Server>)` des Kerns in der UI-Sprache; die CSV behält die kanonische Form. */
export function cloudRecipient(t: TFn, cell: string): string {
  const m = /^Ollama Cloud \((?:(\S+) )?via (.+)\)$/.exec(cell);
  if (!m) return cell;
  const [, host, server] = m;
  return host ? t("ai-consent-ollama-cloud-host", { host, server }) : t("ai-consent-ollama-cloud", { server });
}

/** Die Tabelle liegt in einem fokussierbaren, scrollbaren Bereich (breite Tabelle; axe `scrollable-region-focusable`). */
export function DataFlowTable({ columns, rows, caption, label }: { columns: string[]; rows: ConsentRowView[]; caption?: string; label: string }) {
  const t = useT();
  const unencrypted = t("ai-consent-unencrypted");
  return (
    <div className="os-ai-scroll" role="region" aria-label={label} tabIndex={0}>
    <table className="os-ai-table" data-ai-dataflow>
      {caption && <caption>{caption}</caption>}
      <thead>
        <tr>{columns.map((c) => <th key={c} scope="col">{c}</th>)}</tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={`${r.key.provider}|${r.key.origin ?? ""}|${r.key.task}|${r.key.fields.join(",")}`} data-task={r.key.task} data-provider={r.key.provider}>
            {r.cells.map((cell, i) => <td key={columns[i] ?? i} data-col={columns[i]}>{columns[i] === "Provider" && inOllamaCloud(r) ? cloudRecipient(t, cell) : cell}{columns[i] === "Host" && r.unencrypted && <span className="os-ai-warning" data-ai-unencrypted> ({unencrypted})</span>}</td>)}
          </tr>
        ))}
      </tbody>
    </table>
    </div>
  );
}
