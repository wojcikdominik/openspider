// Prompt-Tester (04 INTEG-170): ein Prompt des Entwurfs für eine URL des geöffneten Crawls. Gesendet und gerechnet wird im Kern; das
// Testbudget der Sitzung ist dasselbe wie im Fragentester (08 AI-042).
import { useEffect, useState } from "react";
import { Play } from "lucide-react";
import { useFormat, useLanguageStore, useT } from "../../../../i18n";
import { toCmdError, type CmdError } from "../../../../ipc/errors";
import { useSession } from "../../../../state/session";
import { Button, Dialog, IconButton, TextField } from "../../../../ui/primitives";
import { requestConsent } from "../../consent/ConsentDialog";
import { microToUsd } from "../../decisions/run/model";
import { PENDING_CONSENT, useTestBudget } from "../../tester/api";
import "../../tester/tester.css";
import { libraryMessage } from "../library/LibraryDialog";
import type { PromptDraft, PromptProviders } from "../model";
import { readTestBudget, testPrompt, type PromptTestOutcome, type PromptTestResult } from "./api";

const answerText = (answer: unknown): string => (typeof answer === "string" ? answer : JSON.stringify(answer, null, 2));

function Result({ result }: { result: PromptTestResult }) {
  const t = useT();
  const fmt = useFormat();
  const number = (n: number | null) => (n === null ? "–" : fmt.integer(n));
  return (
    <section className="os-ai-tester-result" aria-label={t("ai-prompt-test-result")}>
      <dl>
        <dt>{t("ai-prompt-test-status")}</dt><dd data-status>{result.status}</dd>
        <dt>{t("ai-prompt-test-tokens")}</dt><dd>{t("ai-prompt-test-tokens-value", { input: number(result.inputTokens), output: number(result.outputTokens) })}</dd>
        <dt>{t("ai-prompt-test-duration")}</dt><dd>{result.durationMs === null ? "–" : `${fmt.integer(result.durationMs)} ms`}</dd>
      </dl>
      {result.status === PENDING_CONSENT && <p role="status">{t("ai-prompt-test-consent")}</p>}
      {result.cacheHit && <p className="os-hint">{t("ai-prompt-test-cached")}</p>}
      {result.answer !== null && (
        <>
          <h3>{t("ai-prompt-test-answer")}</h3>
          <pre data-answer tabIndex={0}>{answerText(result.answer)}</pre>
        </>
      )}
      {result.system && (
        <>
          <h3>{t("ai-prompt-test-system")}</h3>
          <pre data-system tabIndex={0}>{result.system}</pre>
        </>
      )}
      {result.empty && <p className="os-hint" data-empty-input>{t(`ai-prompt-test-empty-${result.empty.sends ? "sent" : "skipped"}-${result.empty.byPrompt ? "prompt" : "provider"}`)}</p>}
      {result.input.length > 0 && <h3>{t("ai-prompt-test-input")}</h3>}
      {result.input.map((part, i) => <pre key={i} data-input tabIndex={0}>{part}</pre>)}
      {result.truncated && <p className="os-hint">{t("ai-prompt-test-truncated")}</p>}
      {result.exchanges.map((e, i) => (
        <details key={i}>
          <summary>{t("ai-prompt-test-request", { number: i + 1 })}</summary>
          <pre data-body tabIndex={0}>{JSON.stringify(e.body, null, 2)}</pre>
          <pre data-reply tabIndex={0}>{e.reply ?? t("ai-prompt-test-no-reply")}</pre>
        </details>
      ))}
    </section>
  );
}

function PromptTester({ prompt, providers }: { prompt: PromptDraft; providers: PromptProviders }) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const budget = useTestBudget();
  const crawl = useSession((s) => s.crawl);
  const [url, setUrl] = useState("");
  const [starting, setStarting] = useState(false);
  const [opId, setOpId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<PromptTestResult | null>(null);
  const status = useSession((s) => (opId ? s.ops[opId] : undefined));

  const message = (e: CmdError): string => {
    if (e.messageKey === "err-ai-tester-url") return t("ai-prompt-test-err-url", { url: e.detail ?? "" });
    if (e.messageKey === "err-ai-tester-budget") return t("ai-prompt-test-budget-reached");
    return libraryMessage(e, t, lang);
  };
  useEffect(() => {
    let live = true;
    readTestBudget().then((h) => live && setOpId(h.opId), () => undefined);
    return () => { live = false; };
  }, []);
  useEffect(() => {
    if (!status || status.state === "running") return;
    setOpId(null);
    if (status.state === "done") {
      const outcome = status.result as unknown as PromptTestOutcome;
      useTestBudget.setState(outcome.budget);
      if (outcome.result) setResult(outcome.result);
    } else if (status.state === "failed" && status.error) setError(message(status.error));
  }, [status]);

  const busy = starting || opId !== null;
  const start = async () => {
    setError(null);
    setResult(null);
    setStarting(true);
    try {
      // Der Dialog fragt nach den Feldern des Entwurfs, solange er im Kern vorgemerkt ist; der Test hebt das wieder auf.
      await testPrompt(prompt, url.trim(), providers, true);
      let granted = false;
      try {
        granted = await requestConsent();
      } finally {
        if (!granted) await readTestBudget();
      }
      if (granted) setOpId((await testPrompt(prompt, url.trim(), providers)).opId);
    } catch (e) {
      setError(message(toCmdError(e)));
    } finally {
      setStarting(false);
    }
  };
  return (
    <div className="os-ai-tester">
      <p className="os-hint">{t(crawl ? "ai-prompt-test-help" : "ai-prompt-test-no-crawl")}</p>
      <TextField label={t("ai-prompt-test-url")} value={url} onChange={setUrl} inputMode="url" />
      <p className="os-hint">{t("ai-prompt-test-budget", { spent: microToUsd(budget.spentMicroUsd, lang), limit: microToUsd(budget.limitMicroUsd, lang) })}</p>
      {budget.exhausted && <p role="alert">{t("ai-prompt-test-budget-reached")}</p>}
      <div><Button variant="primary" isDisabled={!crawl || busy || budget.exhausted || !url.trim()} onPress={() => void start()}>{t("ai-prompt-test-run")}</Button></div>
      {busy && <p role="status">{t("ai-prompt-test-busy")}</p>}
      {error && <p role="alert">{error}</p>}
      {result && <Result result={result} />}
    </div>
  );
}

/** ▶ an einem Prompt: öffnet den Tester. */
export function PromptTestButton({ prompt, name, providers }: { prompt: PromptDraft; name: string; providers: PromptProviders }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  return (
    <>
      <IconButton label={t("ai-prompt-test-open", { name })} icon={<Play size={16} aria-hidden />} onPress={() => setOpen(true)} />
      <Dialog title={t("ai-prompt-test-title", { name })} isOpen={open} onOpenChange={setOpen} size="large" isDismissable={false}
        footer={(close) => <Button onPress={() => { close(); setOpen(false); }}>{t("ai-prompt-test-close")}</Button>}>
        <PromptTester prompt={prompt} providers={providers} />
      </Dialog>
    </>
  );
}
