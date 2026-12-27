// Ansicht „Audit und Maßnahmenplan“ (M4-M01; 08 AI-106, AI-107): Optionen, Lauf mit Einwilligung und Voranschlag, Bericht mit
// markierten Zahlen, Export. Texte des Modells und der Website erscheinen nur als Text, nie als HTML oder Link.
import "../settings/ai.css";
import "./audit.css";
import { useCallback, useEffect, useRef, useState } from "react";
import { useT } from "../../../i18n";
import { client } from "../../../ipc/client";
import { toCmdError, type CmdError } from "../../../ipc/errors";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { Button, Checkbox, Select, TextField } from "../../../ui/primitives";
import { lockHint, useAiCrawlLock } from "../cost/lock";
import { startAiRun } from "../run";
import { waitForOp } from "../search/api";
import {
  FORMATS,
  auditApi,
  auditErrorText,
  exportName,
  nativeAuditDesktop,
  type AuditDesktop,
  type AuditOptions,
  type AuditState,
  type Block,
  type Format,
  type Line,
  type Plan,
  type RunResult,
} from "./api";

type Message = { kind: "ok" | "error"; text: string } | null;
/** Auswahlwert für „Ganzer Crawl“; Segmentnamen tragen ein Präfix und können ihm nicht gleichen. */
const WHOLE = "all";
const ENDS = ["Completed", "Stopped", "Paused", "Aborted", "NeedsConfirmation"];

function Notice({ message, name }: { message: Message; name: string }) {
  if (!message) return null;
  return <p className={message.kind === "error" ? "os-error" : "os-hint"} role={message.kind === "error" ? "alert" : "status"} data-ai-audit-message={name}>{message.text}</p>;
}

function Text({ line }: { line: Line }) {
  return line.map((part, i) => {
    if ("number" in part) return <span key={i} data-fact={part.number.key}>{part.number.text}</span>;
    if ("address" in part) return <code key={i}>{part.address}</code>;
    return <span key={i}>{part.text}</span>;
  });
}

function BlockView({ block }: { block: Block }) {
  if ("section" in block) return <h4 className="os-settings-heading">{block.section}</h4>;
  if ("subsection" in block) return <h5><Text line={block.subsection} /></h5>;
  if ("paragraph" in block) return <p><Text line={block.paragraph} /></p>;
  if ("note" in block) return <p className="os-hint" data-ai-audit-note>{block.note}</p>;
  if ("list" in block) {
    const items = block.list.items.map((item, i) => <li key={i}><Text line={item} /></li>);
    return block.list.ordered ? <ol>{items}</ol> : <ul>{items}</ul>;
  }
  return (
    <table className="os-ai-table">
      <thead><tr>{block.table.header.map((h) => <th key={h} scope="col">{h}</th>)}</tr></thead>
      <tbody>{block.table.rows.map((row, i) => <tr key={i}>{row.map((cell, j) => <td key={j}><Text line={cell} /></td>)}</tr>)}</tbody>
    </table>
  );
}

function Report({ plan }: { plan: Plan }) {
  const t = useT();
  return (
    <div className="os-ai-audit-report" role="region" aria-label={t("ai-audit-report")} tabIndex={0} lang={plan.language} data-ai-audit-report>
      {plan.blocks.map((block, i) => <BlockView key={i} block={block} />)}
    </div>
  );
}

function OptionFields({ value, segments, isDisabled, onChange }: { value: AuditOptions; segments: string[]; isDisabled: boolean; onChange(o: AuditOptions): void }) {
  const t = useT();
  const select = <K extends "language" | "scope" | "audience">(key: K, values: readonly AuditOptions[K][]) => (
    <Select label={t(`ai-audit-${key}`)} value={value[key]} isDisabled={isDisabled} onChange={(v) => onChange({ ...value, [key]: v })}
      options={values.map((v) => ({ value: v as string, label: t(`ai-audit-${key}-${v}`) }))} />
  );
  return (
    <>
      <div className="os-ai-audit-row">
        {select("language", ["de", "en"])}
        {select("scope", ["top10", "top20", "all"])}
        {select("audience", ["management", "implementation"])}
        {segments.length > 0 && (
          <Select label={t("ai-audit-segment")} value={value.segment === null ? WHOLE : `s:${value.segment}`} isDisabled={isDisabled}
            onChange={(v) => onChange({ ...value, segment: v === WHOLE ? null : v.slice(2) })}
            options={[{ value: WHOLE, label: t("ai-audit-segment-all") }, ...segments.map((s) => ({ value: `s:${s}`, label: s }))]} />
        )}
      </div>
      <Checkbox isSelected={value.examples} isDisabled={isDisabled} onChange={(examples) => onChange({ ...value, examples })}>{t("ai-audit-examples")}</Checkbox>
      <p className="os-hint">{t("ai-audit-data-hint")}</p>
    </>
  );
}

function ExportSection({ plan, desktop }: { plan: Plan; desktop: AuditDesktop }) {
  const t = useT();
  const [format, setFormat] = useState<Format>("html");
  const [logo, setLogo] = useState("");
  const [color, setColor] = useState("");
  const [path, setPath] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message>(null);
  const native = client.transportName === "tauri" || desktop !== nativeAuditDesktop;
  const styled = format === "html" || format === "pdf" || format === "docx";
  const write = async (target: string) => {
    setBusy(true);
    setMessage(null);
    try {
      const r = await auditApi.export({ format, logoPath: (styled && logo.trim()) || null, headingColor: (styled && color.trim()) || null }, target);
      setPath(null);
      setMessage({ kind: "ok", text: t("ai-audit-exported", { path: r.path }) });
    } catch (e) {
      setMessage({ kind: "error", text: auditErrorText(t, toCmdError(e)) });
    } finally {
      setBusy(false);
    }
  };
  const start = async () => {
    const chosen = desktop.save(t("ai-audit-export"), exportName(plan, format));
    if (chosen === null) return setPath("");
    const target = await chosen;
    if (target) await write(target);
  };
  return (
    <section className="os-ai-audit" aria-labelledby="ai-audit-export" data-ai-audit-export>
      <h4 id="ai-audit-export" className="os-settings-heading">{t("ai-audit-export-heading")}</h4>
      <div className="os-ai-audit-row">
        <Select label={t("ai-audit-format")} value={format} isDisabled={busy} onChange={(v) => setFormat(v as Format)}
          options={FORMATS.map((f) => ({ value: f, label: t(`ai-audit-format-${f}`) }))} />
        {styled && (
          <>
            <TextField label={t("ai-audit-logo")} value={logo} onChange={setLogo} isDisabled={busy} />
            {native && <Button isDisabled={busy} aria-label={t("ai-audit-choose-logo")} onPress={() => void desktop.openLogo(t("ai-audit-logo"))?.then((p) => { if (p) setLogo(p); })}>{t("ai-audit-choose")}</Button>}
            <TextField label={t("ai-audit-color")} value={color} placeholder="#1A2B3C" onChange={setColor} isDisabled={busy} />
          </>
        )}
        <Button isDisabled={busy} onPress={() => void start()}>{t("ai-audit-export")}</Button>
      </div>
      {format === "docx" && <p className="os-hint">{t("ai-audit-docx-hint")}</p>}
      {path !== null && (
        <div className="os-ai-audit-row">
          <TextField label={t("ai-audit-path")} value={path} placeholder={exportName(plan, format)} onChange={setPath} isDisabled={busy} />
          <Button isDisabled={busy || path.trim() === ""} onPress={() => void write(path.trim())}>{t("ai-audit-write")}</Button>
          <Button isDisabled={busy} onPress={() => setPath(null)}>{t("ai-audit-cancel")}</Button>
        </div>
      )}
      <Notice message={message} name="export" />
    </section>
  );
}

/** Inhalt der Ansicht (ohne Rahmen; der Host legt ihn in einen Dialog). */
export function AuditBody({ desktop = nativeAuditDesktop }: { desktop?: AuditDesktop }) {
  const t = useT();
  const crawlId = useSession((s) => s.crawl?.crawlId ?? null);
  const language = usePrefs((s) => s.language);
  const lock = useAiCrawlLock();
  const [state, setState] = useState<AuditState | null>(null);
  const [draft, setDraft] = useState<AuditOptions | null>(null);
  const [error, setError] = useState<CmdError | null>(null);
  const [message, setMessage] = useState<Message>(null);
  const [busy, setBusy] = useState(false);
  const [version, setVersion] = useState(0);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => { setState(null); setDraft(null); setMessage(null); }, [crawlId]);
  useEffect(() => {
    const abort = new AbortController();
    auditApi.get(abort.signal)
      .then((s) => { if (!abort.signal.aborted) { setError(null); setState(s); } })
      .catch((e) => { if (!abort.signal.aborted) setError(toCmdError(e)); });
    return () => abort.abort();
  }, [crawlId, version]);
  const run = useCallback(async (options: AuditOptions): Promise<Message> => {
    const started = await startAiRun({ tasks: ["audit-summary"], sample: null, budgetMicroUsd: null }, "ai.auditRun", { prepare: () => auditApi.plan(options) });
    if (started.state === "declined") return { kind: "ok", text: t("ai-audit-declined") };
    if (started.state === "failed") return { kind: "error", text: auditErrorText(t, started.error) };
    const done = await waitForOp(started.op.opId);
    if (done.state !== "done") return { kind: "error", text: done.error ? auditErrorText(t, done.error) : t("ai-audit-cancelled") };
    const r = done.result as unknown as RunResult;
    if (r.commitErrors.length > 0 || !ENDS.includes(r.end)) return { kind: "error", text: t("ai-audit-save-failed") };
    if (r.end !== "Completed") return { kind: "error", text: t(`ai-audit-end-${r.end}`) };
    if (r.created) {
      const text = t(r.removedNumbers > 0 ? "ai-audit-done-checked" : "ai-audit-done", { requests: r.requests, removed: r.removedNumbers });
      const pending = r.pendingSegments ?? [];
      return { kind: "ok", text: pending.length > 0 ? `${text} ${t("ai-audit-done-pending", { segments: pending.join(", ") })}` : text };
    }
    const statuses = Object.keys(r.statuses);
    return statuses.length === 0 ? { kind: "ok", text: t("ai-audit-no-issues") } : { kind: "error", text: t("ai-audit-no-answer", { status: statuses.join(", ") }) };
  }, [t]);
  const start = async (options: AuditOptions) => {
    setBusy(true);
    setMessage(null);
    let next: Message;
    try {
      next = await run(options);
    } catch (e) {
      next = { kind: "error", text: auditErrorText(t, toCmdError(e)) };
    }
    if (!mounted.current) return;
    setMessage(next);
    setBusy(false);
    setVersion((n) => n + 1);
  };
  if (error?.code === "NoCrawl") return <p className="os-hint" data-ai-audit-no-crawl>{t("ai-audit-no-crawl")}</p>;
  const initial: AuditOptions = { language: language === "de" ? "de" : "en", scope: "top20", audience: "implementation", segment: null, examples: true };
  const options = draft ?? state?.plan?.options ?? initial;
  const blocked = busy || !!lock;
  return (
    <div className="os-ai-audit" data-ai-audit aria-busy={busy}>
      {lock && <p className="os-hint" role="note">{lockHint(t, lock)}</p>}
      <Notice message={message} name="run" />
      {busy && <p className="os-hint" role="status">{t("ai-audit-running")}</p>}
      {error && <p className="os-error" role="alert">{auditErrorText(t, error)}</p>}
      {!state && !error && <p className="os-hint">{t("ai-audit-loading")}</p>}
      {state && (
        <>
          <OptionFields value={options} segments={state.segments} isDisabled={blocked} onChange={setDraft} />
          <div className="os-ai-audit-row">
            <Button variant="primary" isDisabled={blocked} onPress={() => void start(options)}>{t(state.plan ? "ai-audit-restart" : "ai-audit-start")}</Button>
          </div>
        </>
      )}
      {state?.plan && (
        <>
          <Report plan={state.plan} />
          <ExportSection plan={state.plan} desktop={desktop} />
        </>
      )}
    </div>
  );
}
