// M4-V01c (08 AI-070, Nachtrag 01.12.2026, K4-105): Dialog „Vorschläge erzeugen“ – Elemente (Vorbelegung aus dem Profil),
// Geltungsbereich (Standard, markierte URLs, Segment, alle indexierbaren), Zahl der betroffenen Einträge (`ai.suggestPlan`,
// liest nur), optional Fokus-Begriff-Datei (`ai.suggestFocusImport`). „Weiter“ startet über `startSuggestRun`
// (Einwilligung → Kostenvoranschlag mit dem gewählten Bereich → Lauf).
import { useEffect, useMemo, useState, type ChangeEvent } from "react";
import { useT } from "../../../i18n";
import { client } from "../../../ipc/client";
import { config as configApi } from "../../../ipc/config";
import { toCmdError } from "../../../ipc/errors";
import { Checkbox, Dialog, DialogFooter, RadioGroup, Select } from "../../../ui/primitives";
import { ELEMENTS, suggestApi, type ElementId } from "./model";
import { startSuggestRun } from "./run";
import { closeSuggestStart, profileElements, runArgsOf, scopeOf, segmentsOf, useSuggestStart, type ScopeKind } from "./start";

type Plan = { elements?: { element?: string; entries?: number; excluded?: number; urlIds?: number[] }[] };

/** URLs (Vereinigung über die Elemente) und Einträge (Summe je Element) einer Planung. */
export function planCounts(plan: Plan): { urls: number; entries: number } {
  const els = plan.elements ?? [];
  const urls = new Set(els.flatMap((e) => e.urlIds ?? []));
  return { urls: urls.size, entries: els.reduce((n, e) => n + (e.entries ?? 0), 0) };
}

/** Alt-Text-Einträge sind Bilder und werden getrennt gezählt (AI-070, Nachtrag 22.12.2026); `excluded` = SVG bzw. zu groß. */
export function imageCounts(plan: Plan): { images: number; excluded: number } | null {
  const alt = plan.elements?.find((e) => e.element === "alt");
  return alt ? { images: alt.entries ?? 0, excluded: alt.excluded ?? 0 } : null;
}

export function StartDialog() {
  const open = useSuggestStart((s) => s.open);
  return open ? <OpenStartDialog /> : null;
}

function OpenStartDialog() {
  const t = useT();
  const preset = useSuggestStart((s) => s.preset);
  const [elements, setElements] = useState<ElementId[] | null>(null);
  const [segments, setSegments] = useState<{ id: number; name: string }[]>([]);
  const [kind, setKind] = useState<ScopeKind>(preset.scope);
  const [segment, setSegment] = useState<number | null>(null);
  const [count, setCount] = useState<{ urls: number; entries: number } | null>(null);
  const [images, setImages] = useState<{ images: number; excluded: number } | null>(null);
  const [planError, setPlanError] = useState<string | null>(null);
  const [focus, setFocus] = useState<{ text: string; error: boolean } | null>(null);

  useEffect(() => {
    void configApi.get().then((dto) => {
      setElements(preset.elements ?? profileElements(dto.config));
      const list = segmentsOf(dto.config);
      setSegments(list);
      setSegment(list[0]?.id ?? null);
    }, () => setElements(preset.elements ?? ["title"]));
  }, []);

  const scope = useMemo(() => scopeOf(kind, preset.urlIds, segment), [kind, preset.urlIds, segment]);
  const args = useMemo(() => runArgsOf(elements ?? [], scope), [elements, scope]);

  // Zahl der betroffenen Einträge: dieselbe Planung wie der Lauf (liest nur).
  useEffect(() => {
    if (!elements?.length) { setCount({ urls: 0, entries: 0 }); return; }
    let alive = true;
    setCount(null);
    setPlanError(null);
    void client.invoke<Plan>("ai.suggestPlan", { tasks: args.tasks, elements: args.elements, scope: args.scope }).then(
      (plan) => { if (alive) { setCount(planCounts(plan)); setImages(imageCounts(plan)); } },
      (e: unknown) => { if (alive) { setCount({ urls: 0, entries: 0 }); setPlanError(t(toCmdError(e).messageKey)); } },
    );
    return () => { alive = false; };
  }, [args]);

  const toggle = (id: ElementId, on: boolean) =>
    setElements((prev) => { const next = (prev ?? []).filter((e) => e !== id); return on ? ELEMENTS.filter((e) => e === id || next.includes(e)) : next; });

  const importFocus = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.currentTarget.files?.[0];
    if (!file) return;
    try {
      const result = await suggestApi.focusImport(await file.text());
      const unknown = result.unknown.length ? ` · ${t("ai-suggestions-start-focus-unknown", { count: result.unknown.length })}` : "";
      setFocus({ text: t("ai-suggestions-start-focus-done", { imported: result.imported }) + unknown, error: false });
    } catch (err) {
      const c = toCmdError(err);
      // M4-V01c-N2: abgelehnte Datei mit Meldung am Feld; die bisherigen Fokus-Begriffe bleiben (Kern).
      const detail = c.messageKey === "err-suggest-focus" ? t("ai-suggestions-start-focus-invalid") : c.detail ?? t(c.messageKey);
      setFocus({ text: t("ai-suggestions-start-focus-failed", { detail }), error: true });
    }
  };

  const next = () => {
    if (!elements?.length || !count?.entries) return;
    closeSuggestStart();
    void startSuggestRun(args);
  };

  const scopeOptions = [
    { value: "default", label: t("ai-suggestions-scope-default") },
    ...(preset.urlIds.length ? [{ value: "selected", label: t("ai-suggestions-scope-selected", { count: preset.urlIds.length }) }] : []),
    ...(segments.length ? [{ value: "segment", label: t("ai-suggestions-scope-segment") }] : []),
    { value: "all", label: t("ai-suggestions-scope-all") },
  ];

  return <Dialog title={t("ai-suggestions-start-title")} isOpen onOpenChange={(o) => { if (!o) closeSuggestStart(); }}
    footer={<DialogFooter okLabel={t("ai-suggestions-start-next")} cancelLabel={t("ai-suggestions-start-cancel")} onOk={next}
      onCancel={closeSuggestStart} okDisabled={!elements?.length || !count?.entries} />}>
    <div className="os-ai-sugg-start" data-ai-suggest-start>
      <fieldset className="os-ai-sugg-start-elements">
        <legend>{t("ai-suggestions-start-elements")}</legend>
        {ELEMENTS.map((id) => <Checkbox key={id} isSelected={!!elements?.includes(id)} isDisabled={elements === null}
          onChange={(on) => toggle(id, on)}>{t(`ai-suggestions-element-${id}`)}</Checkbox>)}
      </fieldset>
      {elements !== null && !elements.length && <p role="alert">{t("ai-suggestions-start-no-element")}</p>}
      <RadioGroup label={t("ai-suggestions-start-scope")} value={kind} onChange={(v) => setKind(v as ScopeKind)} options={scopeOptions} />
      {kind === "segment" && segments.length > 0 && <Select label={t("ai-suggestions-start-segment")} value={String(segment ?? segments[0]!.id)}
        onChange={(v) => setSegment(Number(v))} options={segments.map((s) => ({ value: String(s.id), label: s.name }))} />}
      <p role="status" data-ai-suggest-urls={count?.urls ?? ""} data-ai-suggest-entries={count?.entries ?? ""}>
        {count === null ? t("ai-suggestions-start-counting")
          : elements?.includes("alt") && images
            ? t(elements.length > 1 ? "ai-suggestions-start-count-mixed" : "ai-suggestions-start-count-images", { pages: count.urls - images.images, images: images.images, entries: count.entries })
            : t("ai-suggestions-start-count", { urls: count.urls, entries: count.entries })}
      </p>
      {elements?.includes("alt") && <p className="os-hint">{t("ai-suggestions-start-images-hint")}</p>}
      {elements?.includes("alt") && images !== null && images.excluded > 0 && <p className="os-hint">{t("ai-suggestions-start-excluded", { count: images.excluded })}</p>}
      {planError && <p role="alert">{planError}</p>}
      <label className="os-ai-sugg-start-focus">
        <span>{t("ai-suggestions-start-focus")}</span>
        <input type="file" accept=".csv,text/csv" onChange={(e) => void importFocus(e)} />
      </label>
      {focus && <p role={focus.error ? "alert" : "status"} data-ai-suggest-focus={focus.error ? "error" : "ok"}>{focus.text}</p>}
    </div>
  </Dialog>;
}
