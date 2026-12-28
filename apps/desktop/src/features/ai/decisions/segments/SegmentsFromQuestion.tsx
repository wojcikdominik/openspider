// Schaltfläche und Dialog „Segmente aus Frage erzeugen…“ am Tab „AI Decisions“ (08 AI-040, M4-D04). Gespeicherte
// Filteransichten als zweites Ziel gibt es im Produkt nicht; der Dialog bietet deshalb nur Segmente an.
import { useEffect, useMemo, useState } from "react";
import { useFormat, useT } from "../../../../i18n";
import { catalog } from "../../../../ipc/catalog";
import type { FilterCountRow } from "../../../../ipc/gen/FilterCountRow";
import { segment as segmentApi } from "../../../../ipc/segment";
import { Button, Checkbox, Dialog, DialogFooter, Select } from "../../../../ui/primitives";
import { loadConfig } from "../api";
import { activeQuestions, type QuestionInfo } from "../model";
import { appendSegments, definitionValues, valueOptions } from "./model";

const library = import.meta.glob<{ id: string }>("../../../../../../../resources/ai/questions/library/*.question.json", { eager: true, import: "default" });

interface Loaded {
  questions: QuestionInfo[];
  definitions: Map<string, unknown>;
  counts: FilterCountRow[];
}

async function load(): Promise<Loaded> {
  const [dto, counts] = await Promise.all([loadConfig(), catalog.filterCounts({ segment: null, compare: null })]);
  const profile = (dto.config as { ai?: { questions?: { id: string }[] } } | null)?.ai?.questions ?? [];
  // Bei gleicher Kennung gewinnt die Systemfrage (AI-031, K4-63).
  const definitions = new Map<string, unknown>([...profile, ...Object.values(library)].map((d) => [d.id, d]));
  return { questions: activeQuestions(dto.config), definitions, counts: counts.filters };
}

const errorText = (e: unknown) => String((e as { messageKey?: string })?.messageKey ?? e);

function SegmentsDialogBody({ close, onDone }: { close: () => void; onDone: (message: string) => void }) {
  const t = useT();
  const fmt = useFormat();
  const [data, setData] = useState<Loaded | null>(null);
  const [question, setQuestion] = useState("");
  const [off, setOff] = useState<ReadonlySet<string>>(new Set());
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let live = true;
    load().then((d) => {
      if (!live) return;
      setData(d);
      setQuestion(d.questions[0]?.id ?? "");
    }, (e: unknown) => { if (live) setError(errorText(e)); });
    return () => { live = false; };
  }, []);
  const q = data?.questions.find((x) => x.id === question);
  const options = useMemo(() => (q && data ? valueOptions(q, definitionValues(data.definitions.get(q.id)), data.counts) : []), [q, data]);
  const chosen = options.filter((o) => !off.has(o.name));
  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      const plan = appendSegments(await segmentApi.list(), chosen);
      if (plan.added.length) {
        await segmentApi.save({ segments: plan.segments });
        await segmentApi.reassign();
      }
      onDone([
        t("ai-segments-added", { count: plan.added.length }),
        ...(plan.skipped.length ? [t("ai-segments-skipped", { names: plan.skipped.join(", ") })] : []),
      ].join(" "));
      close();
    } catch (e) {
      setError(errorText(e));
      setSaving(false);
    }
  };
  return <Dialog title={t("ai-segments-title")} isOpen onOpenChange={(o) => { if (!o) close(); }} description={t("ai-segments-help")}
    footer={<DialogFooter okLabel={t("ai-segments-ok")} cancelLabel={t("ui-dialog-cancel")} onOk={() => void save()} onCancel={close} okDisabled={saving || chosen.length === 0} />}>
    {data && data.questions.length > 0 && <Select label={t("ai-segments-question")} value={question} onChange={(v) => { setQuestion(v); setOff(new Set()); }}
      options={data.questions.map((x) => ({ value: x.id, label: x.name }))} />}
    {data && options.length === 0 && <p role="status">{t("ai-segments-none")}</p>}
    {options.length > 0 && <ul className="os-ai-segments-values" aria-label={t("ai-segments-values")}>
      {options.map((o) => <li key={o.name} data-value={o.value}>
        <Checkbox isSelected={!off.has(o.name)} onChange={(on) => setOff((cur) => {
          const next = new Set(cur);
          if (on) next.delete(o.name);
          else next.add(o.name);
          return next;
        })}>{t("ai-segments-value", { name: o.name, urls: fmt.integer(o.count) })}</Checkbox>
      </li>)}
    </ul>}
    <p className="os-hint">{t("ai-segments-order")}</p>
    {error && <p role="alert">{t("ai-segments-failed", { detail: error })}</p>}
  </Dialog>;
}

export function SegmentsFromQuestion() {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  return <>
    <Button onPress={() => { setMessage(null); setOpen(true); }}>{t("ai-segments-open")}</Button>
    {message && <p role="status">{message}</p>}
    {open && <SegmentsDialogBody close={() => setOpen(false)} onDone={setMessage} />}
  </>;
}
