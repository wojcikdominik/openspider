// Zahnrad-Dialog des Cluster-Diagramms (INTEG-186, INTEG-189): Stichprobe, Projektion mit Voreinstellung, Gruppenbildung, Seed.
import { useState } from "react";
import { getFormatters, useT } from "../../../i18n";
import { Checkbox, Dialog, DialogFooter } from "../../../ui/primitives";
import { NumberField, SelectField } from "../Sidebar";
import { paramsOf, withParam, type ClusterInfo, type ClusterOptions, type Clustering, type PresetId, type Projection } from "./model";

export function SettingsDialog({ info, options, onClose, onApply }: { info: ClusterInfo; options: ClusterOptions; onClose: () => void; onApply: (options: ClusterOptions) => void }) {
  const t = useT();
  const fmt = getFormatters();
  const [draft, setDraft] = useState(options);
  const set = (patch: Partial<ClusterOptions>) => setDraft((d) => ({ ...d, ...patch }));
  const p = paramsOf(draft, info);
  const { limits } = info;
  const automatic = draft.k === null;
  return (
    <Dialog title={t("cluster-settings")} isOpen onOpenChange={(open) => !open && onClose()} footer={<DialogFooter okLabel={t("cluster-apply")} cancelLabel={t("ui-dialog-cancel")} onOk={() => onApply(draft)} onCancel={onClose} />}>
      <div className="os-viz-cluster-form">
        <NumberField label={t("cluster-sample", { min: fmt.integer(limits.sampleSize[0]), max: fmt.integer(limits.sampleSize[1]) })} value={draft.sampleSize} min={limits.sampleSize[0]} max={limits.sampleSize[1]} onCommit={(v) => set({ sampleSize: Math.round(v) })} />
        <SelectField label={t("cluster-projection")} value={draft.projection} onChange={(v) => set({ projection: v as Projection })} options={[{ value: "umap", label: "UMAP" }, { value: "tsne", label: "t-SNE" }]} />
        <SelectField label={t("cluster-preset")} value={draft.preset} onChange={(v) => setDraft((d) => (v === "custom" ? withParam(d, info, {}) : { ...d, preset: v as PresetId }))} options={(["local", "balanced", "global", "custom"] as const).map((v) => ({ value: v, label: t(`cluster-preset-${v}`) }))} />
        {draft.projection === "umap" ? (
          <>
            <NumberField label={t("cluster-n-neighbors")} value={p.nNeighbors} min={limits.nNeighbors[0]} max={limits.nNeighbors[1]} onCommit={(v) => setDraft((d) => withParam(d, info, { nNeighbors: Math.round(v) }))} />
            <NumberField label={t("cluster-min-dist")} value={p.minDist} min={limits.minDist[0]} max={limits.minDist[1]} step={0.01} onCommit={(v) => setDraft((d) => withParam(d, info, { minDist: v }))} />
          </>
        ) : (
          <NumberField label={t("cluster-perplexity")} value={p.perplexity} min={limits.perplexity[0]} max={limits.perplexity[1]} onCommit={(v) => setDraft((d) => withParam(d, info, { perplexity: v }))} />
        )}
        <SelectField label={t("cluster-clustering")} value={draft.clustering} onChange={(v) => set({ clustering: v as Clustering })} options={(["kmeans", "hdbscan"] as const).map((v) => ({ value: v, label: t(`cluster-clustering-${v}`) }))} />
        {draft.clustering === "kmeans" ? (
          <>
            <Checkbox isSelected={automatic} onChange={(on) => set({ k: on ? null : 8 })}>{t("cluster-k-automatic")}</Checkbox>
            {!automatic && <NumberField label={t("cluster-k")} value={draft.k ?? 8} min={limits.k[0]} max={limits.k[1]} onCommit={(v) => set({ k: Math.round(v) })} />}
          </>
        ) : (
          <>
            <NumberField label={t("cluster-min-size")} value={draft.minClusterSize} min={limits.minClusterSize[0]} max={limits.minClusterSize[1]} onCommit={(v) => set({ minClusterSize: Math.round(v) })} />
            <p className="os-viz-hint">{t("cluster-hdbscan-hint")}</p>
          </>
        )}
        <NumberField label={t("cluster-seed")} value={draft.seed} min={0} max={2 ** 31 - 1} onCommit={(v) => set({ seed: Math.round(v) })} />
      </div>
    </Dialog>
  );
}
