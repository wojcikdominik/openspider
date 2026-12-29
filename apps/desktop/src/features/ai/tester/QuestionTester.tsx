// Fragentester (08 AI-042, M4-D04): eigene Komponente neben dem Fragen-Editor. Testet gespeicherte Fragen der Bibliothek und
// des Profils, aus dem Fragen-Editor dessen Entwurf (`draft`); gerechnet und gesendet wird nur im Kern (`ai.testerRun`).
import { useEffect, useState } from "react";
import { useFormat, useLanguageStore, useT } from "../../../i18n";
import { toCmdError, type CmdError } from "../../../ipc/errors";
import { useSession } from "../../../state/session";
import { Button, Checkbox, RadioGroup, Select, TextField } from "../../../ui/primitives";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import { requestConsent } from "../consent/ConsentDialog";
import { microToUsd, usdToMicro } from "../decisions/run/model";
import { questionsApi, type QuestionRow } from "../questions/api";
import { runMessage } from "../run";
import { MAX_URLS, parseUrls, PENDING_CONSENT, byItem, readBudget, runTest, useTestBudget, type TestDraft, type TestOutcome, type TestPath, type TestResult, type TestSample } from "./api";
import "./tester.css";

const USABLE = new Set(["ok", "image"]);

/** Kosten einer Anfrage: oft unter 0,0001 USD, daher sechs Nachkommastellen. */
function costUsd(micro: number, lang: string): string {
  const text = (micro / 1_000_000).toFixed(6);
  return lang === "de" ? text.replace(".", ",") : text;
}

function useMessage() {
  const t = useT();
  return (error: CmdError): string => {
    switch (error.messageKey) {
      case "err-ai-tester-url":
        return t("ai-tester-err-url", { url: error.detail ?? "" });
      case "err-ai-tester-budget":
        return t("ai-tester-budget-reached");
      case "err-ai-tester-sample":
        return t("ai-tester-err-sample");
      case "err-ai-tester-question":
        return t("ai-tester-err-question", { detail: error.detail ?? "" });
      case "err-ai-tester-count":
        return t("ai-tester-err-count", { max: MAX_URLS });
      default:
        return runMessage(error, t);
    }
  };
}

function Result({ result, draft }: { result: TestResult; draft: boolean }) {
  const t = useT();
  const fmt = useFormat();
  const lang = useLanguageStore((s) => s.lang);
  const cost = result.priceUnknown ? t("ai-tester-cost-unknown") : costUsd(result.costMicroUsd, lang);
  return <section className="os-ai-tester-result" data-path={result.path} aria-label={t(`ai-tester-path-${result.path}`)}>
    <h5>{t(`ai-tester-path-${result.path}`)}</h5>
    <dl>
      <dt>{t("ai-tester-source")}</dt><dd data-source>{result.source ?? "–"}</dd>
      <dt>{t("ai-tester-model")}</dt><dd>{result.model ?? "–"}</dd>
      <dt>{t("ai-tester-status")}</dt><dd>{result.status ?? t("ai-tester-no-entry")}</dd>
      <dt>{t("ai-tester-tokens")}</dt><dd>{t("ai-tester-tokens-value", { input: fmt.integer(result.inputTokens), output: fmt.integer(result.outputTokens) })}</dd>
      <dt>{t("ai-tester-cost")}</dt><dd>{cost}</dd>
    </dl>
    {result.status === PENDING_CONSENT && <p role="status">{t(draft ? "ai-tester-consent-draft" : "ai-tester-consent")}</p>}
    {result.cacheHit && <p role="status">{t("ai-tester-cached")}</p>}
    <table><caption>{t("ai-tester-columns")}</caption><tbody>
      {result.columns.map((c) => <tr key={c.column}><th scope="row">{c.column}</th><td>{c.value === null ? "–" : String(c.value)}</td></tr>)}
    </tbody></table>
    {result.input !== null && <details open><summary>{t("ai-tester-input")}</summary><pre data-input tabIndex={0}>{result.input}</pre></details>}
    {result.exchanges.map((e, i) => <div key={i}>
      <details><summary>{t("ai-tester-body", { number: i + 1 })}</summary><pre data-body tabIndex={0}>{JSON.stringify(e.body, null, 2)}</pre></details>
      <details><summary>{t("ai-tester-reply", { number: i + 1 })}</summary><pre data-reply tabIndex={0}>{e.reply ?? t("ai-tester-no-reply")}</pre></details>
    </div>)}
  </section>;
}

function Budget({ busy, onChange }: { busy: boolean; onChange: (micro: number) => void }) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const budget = useTestBudget();
  const [text, setText] = useState<string | null>(null);
  const micro = text === null ? budget.limitMicroUsd : usdToMicro(text);
  return <div className="os-ai-tester-budget">
    <TextField label={t("ai-tester-budget")} value={text ?? microToUsd(budget.limitMicroUsd, lang)} onChange={setText} inputMode="decimal"
      error={micro === null ? t("ai-run-budget-invalid") : null} />
    <Button isDisabled={busy || micro === null || micro === budget.limitMicroUsd} onPress={() => { if (micro !== null) { onChange(micro); setText(null); } }}>{t("ai-tester-budget-apply")}</Button>
    <p>{t("ai-tester-budget-spent", { spent: microToUsd(budget.spentMicroUsd, lang), limit: microToUsd(budget.limitMicroUsd, lang) })}</p>
    {budget.exhausted && <p role="alert">{t("ai-tester-budget-reached")}</p>}
  </div>;
}

/** Liest eine Bilddatei als Base64 ohne `data:`-Vorsatz. */
function readImage(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",", 2)[1] ?? "");
    reader.onerror = () => reject(reader.error ?? new Error("file"));
    reader.readAsDataURL(file);
  });
}

export function QuestionTester({ draft }: { draft?: TestDraft } = {}) {
  const t = useT();
  const message = useMessage();
  const exhausted = useTestBudget((s) => s.exhausted);
  const [questions, setQuestions] = useState<QuestionRow[]>([]);
  const [question, setQuestion] = useState("");
  const [paths, setPaths] = useState<Record<TestPath, boolean>>({ decisions: true, fallback: false });
  const [mode, setMode] = useState("urls");
  const [urls, setUrls] = useState("");
  const [sample, setSample] = useState<TestSample>({});
  const [opId, setOpId] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<TestOutcome | null>(null);
  const status = useSession((s) => (opId ? s.ops[opId] : undefined));

  useEffect(() => {
    let live = true;
    if (!draft) questionsApi.list().then((view) => {
      if (!live) return;
      const rows = [...view.system, ...view.user].filter((q) => USABLE.has(q.state));
      setQuestions(rows);
      setQuestion((cur) => cur || (rows.find((q) => q.active) ?? rows[0])?.id || "");
    }, (e: unknown) => { if (live) setError(message(toCmdError(e))); });
    readBudget().then((h) => { if (live) setOpId(h.opId); }, () => undefined);
    return () => { live = false; };
  }, []);

  useEffect(() => {
    if (!status || status.state === "running") return;
    setOpId(null);
    if (status.state === "done") {
      const result = status.result as unknown as TestOutcome;
      useTestBudget.setState(result.budget);
      if (result.question) setOutcome(result);
    } else if (status.state === "failed" && status.error) setError(message(status.error));
  }, [status]);

  const row = questions.find((q) => q.id === question);
  const image = (draft ?? row)?.subject === "image";
  const list = parseUrls(urls);
  const chosen = (["decisions", "fallback"] as const).filter((p) => paths[p]);
  const filled = image ? !!sample.imageBase64 : [sample.title, sample.metaDescription, sample.h1, sample.text].some((v) => v?.trim());
  const ready = (!!draft || !!row) && chosen.length > 0 && (mode === "urls" ? list.length > 0 && list.length <= MAX_URLS : filled);
  const busy = starting || opId !== null;

  const start = async () => {
    setError(null);
    setOutcome(null);
    setStarting(true);
    try {
      // Der Dialog fragt nach den Feldern des Entwurfs, solange er im Kern vorgemerkt ist; der Test hebt das wieder auf.
      if (draft) await runTest({ definition: draft.text, prepare: true, paths: chosen });
      let granted = false;
      try {
        granted = await requestConsent();
      } finally {
        if (draft && !granted) await readBudget();
      }
      if (!granted) return;
      const handle = await runTest({ ...(draft ? { definition: draft.text } : { question }), paths: chosen, ...(mode === "urls" ? { urls: list } : { sample }) });
      setOpId(handle.opId);
    } catch (e) {
      setError(message(toCmdError(e)));
    } finally {
      setStarting(false);
    }
  };
  const setBudget = (micro: number) => {
    setError(null);
    readBudget(micro).then((h) => setOpId(h.opId), (e: unknown) => setError(message(toCmdError(e))));
  };
  const field = (key: "title" | "metaDescription" | "h1" | "alt") => <TextField label={t(`ai-tester-sample-${key}`)} value={sample[key] ?? ""} onChange={(v) => setSample((s) => ({ ...s, [key]: v }))} />;

  return <div className="os-ai-tester">
    <p className="os-hint">{t(draft ? "ai-tester-help-draft" : "ai-tester-help")}</p>
    {!draft && <Select label={t("ai-tester-question")} value={question} onChange={(v) => { setQuestion(v); setOutcome(null); }} options={questions.map((q) => ({ value: q.id, label: q.name }))} />}
    <fieldset><legend>{t("ai-tester-paths")}</legend>
      {(["decisions", "fallback"] as const).map((p) => <Checkbox key={p} isSelected={paths[p]} onChange={(on) => setPaths((cur) => ({ ...cur, [p]: on }))}>{t(`ai-tester-path-${p}`)}</Checkbox>)}
    </fieldset>
    <RadioGroup label={t("ai-tester-mode")} value={mode} onChange={setMode} orientation="horizontal"
      options={[{ value: "urls", label: t("ai-tester-mode-urls") }, { value: "sample", label: t("ai-tester-mode-sample") }]} />
    {mode === "urls" ? <label className="os-ai-tester-area">{t(image ? "ai-tester-images" : "ai-tester-urls", { max: MAX_URLS })}
      <textarea rows={4} value={urls} onChange={(e) => setUrls(e.currentTarget.value)} aria-invalid={list.length > MAX_URLS || undefined} />
      {list.length > MAX_URLS && <span role="alert">{t("ai-tester-err-count", { max: MAX_URLS })}</span>}
    </label> : image ? <>
      <label className="os-ai-tester-area">{t("ai-tester-sample-image")}
        <input type="file" accept="image/*" onChange={(e) => {
          const file = e.currentTarget.files?.[0];
          if (!file) return setSample((s) => ({ ...s, imageBase64: undefined }));
          readImage(file).then((imageBase64) => setSample((s) => ({ ...s, imageBase64 })), () => setError(t("ai-tester-err-sample")));
        }} />
      </label>
      {field("alt")}
    </> : <>
      {field("title")}
      {field("metaDescription")}
      {field("h1")}
      <label className="os-ai-tester-area">{t("ai-tester-sample-text")}
        <textarea rows={6} value={sample.text ?? ""} onChange={(e) => { const text = e.currentTarget.value; setSample((s) => ({ ...s, text })); }} />
      </label>
    </>}
    <Budget busy={busy} onChange={setBudget} />
    <div><Button variant="primary" isDisabled={!ready || busy || exhausted} onPress={() => void start()}>{t("ai-tester-run")}</Button></div>
    {busy && <p role="status">{t("ai-tester-busy")}</p>}
    {error && <p role="alert">{error}</p>}
    {!outcome && !busy && !error && <EmptyState state={{ code: "NO_DATA_YET" }}><p>{t(draft ? "ai-tester-none-draft" : "ai-tester-none")}</p></EmptyState>}
    {outcome && <div aria-label={t("ai-tester-results")} role="region">
      {byItem(outcome.results).map((group, i) => <article key={i}>
        <h4>{group[0]!.url || t("ai-tester-mode-sample")}</h4>
        <div className="os-ai-tester-compare">{group.map((r) => <Result key={r.path} result={r} draft={!!draft} />)}</div>
      </article>)}
    </div>}
  </div>;
}
