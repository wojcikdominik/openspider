// Cluster-Diagramm im Fenster (INTEG-186, INTEG-188, INTEG-189, UI-101) gegen den Test-Kern.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLanguage } from "../../../i18n";
import { createClient, getClient, setClient } from "../../../ipc/client";
import { connectWindowEvents } from "../../../ipc/events";
import { mainMenuContributions } from "../../../ui/menu/contributions/main";
import { FakeVizCore } from "../fixtures/fakeCore";
import { CLUSTER_DEFAULTS, clusterInfo, clusterResult } from "../fixtures/cluster";
import { windowLabelFor } from "../labels";
import { DEFAULT_STYLE } from "../model/render";
import { isWindowKind, layoutOf } from "../open";
import { VizWindow } from "../VizWindow";
import { clusterScene, lookOf, neighbourPoint, paramsOf, searchPoints, toggleCluster, withParam } from "./model";
import { clusterPainter } from "./render";

let core: FakeVizCore;
let off: () => void = () => undefined;
beforeEach(() => { core = new FakeVizCore(); });
afterEach(async () => { off(); cleanup(); setClient(null); vi.restoreAllMocks(); await setLanguage("en"); });

async function open(): Promise<string> {
  const { snapshotId } = (await core.invoke("viz.open", { kind: "contentCluster" })) as { snapshotId: string };
  const label = windowLabelFor(snapshotId);
  setClient(createClient(core.transport(label)));
  off = connectWindowEvents(getClient(), label);
  render(<VizWindow params={{ snapshotId, kind: "contentCluster", rootUrlId: null, label }} />);
  return snapshotId;
}
const runs = () => core.calls.filter((c) => c.cmd === "viz.cluster").map((c) => c.args as { options: typeof CLUSTER_DEFAULTS; set?: { model: string } });
const legend = () => within(screen.getByRole("list", { name: "Legend" }));

describe("Fenster", () => {
  // spec: INTEG-186
  // spec: INTEG-189
  it("rechnet beim Öffnen mit den Standardwerten und nennt Seiten, Gruppen und Grundlage", async () => {
    await open();
    expect(await screen.findByTestId("cluster-count")).toHaveTextContent("200 pages");
    expect(runs()).toHaveLength(1);
    expect(runs()[0]).toMatchObject({ options: { projection: "umap", preset: "balanced", clustering: "kmeans", sampleSize: 5_000 }, set: { model: "text-embedding-3-small" } });
    expect(screen.getByTestId("cluster-basis")).toHaveTextContent(/^k-means \(on vectors\)$/);
    expect(legend().getAllByRole("button").map((b) => b.textContent)).toEqual(["Cluster 180", "Cluster 260", "Cluster 340", "Cluster 410", "Outliers10"]);
    expect(screen.getByRole("img", { name: /Content clusters with 200 pages/ })).toBeInTheDocument();
  });

  // spec: INTEG-186
  // spec: UI-101
  it("Legende: Klick blendet aus, Suche lässt Ausgeblendetes weg, Alt-Klick zeigt nur einen und danach wieder alle; ohne Neuberechnung", async () => {
    await open();
    await screen.findByTestId("cluster-count");
    const button = (name: RegExp) => legend().getByRole("button", { name });
    const visible = () => window.__osVizCluster!.visible;
    fireEvent.change(screen.getByRole("searchbox", { name: "Search URL" }), { target: { value: "WETTKAMPF-" } });
    expect(screen.getByTestId("viz-search-count")).toHaveTextContent("1 of 20");
    fireEvent.click(button(/^Cluster 4/));
    expect(button(/^Cluster 4/)).toHaveAttribute("aria-pressed", "false");
    expect(visible()).toBe(190);
    // Übrig bleiben die Ausreißer mit dieser Adresse.
    expect(screen.getByTestId("viz-search-count")).toHaveTextContent("1 of 10");
    fireEvent.click(button(/^Cluster 1/), { altKey: true });
    expect(visible()).toBe(80);
    fireEvent.click(button(/^Cluster 1/), { altKey: true });
    expect(visible()).toBe(200);
    fireEvent.keyDown(button(/^Cluster 2/), { key: "Enter", altKey: true });
    expect(visible()).toBe(60);
    expect(runs()).toHaveLength(1);
  });

  // spec: INTEG-189
  it("Dialog: Voreinstellung setzt ihre Werte, eine Änderung von Hand macht daraus „Benutzerdefiniert“", async () => {
    await open();
    await screen.findByTestId("cluster-count");
    fireEvent.click(screen.getByRole("button", { name: "Settings …" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Content cluster settings" }));
    const preset = dialog.getByLabelText("Preset") as HTMLSelectElement;
    const neighbours = () => dialog.getByLabelText(/n_neighbors/) as HTMLInputElement;
    expect([preset.value, neighbours().value]).toEqual(["balanced", "15"]);
    fireEvent.change(preset, { target: { value: "global" } });
    expect([neighbours().value, (dialog.getByLabelText(/min_dist/) as HTMLInputElement).value]).toEqual(["50", "0.5"]);
    fireEvent.change(neighbours(), { target: { value: "33" } });
    fireEvent.blur(neighbours());
    expect(preset.value).toBe("custom");
    expect((dialog.getByLabelText(/min_dist/) as HTMLInputElement).value).toBe("0.5");
    fireEvent.change(preset, { target: { value: "local" } });
    expect(neighbours().value).toBe("5");
    fireEvent.change(dialog.getByLabelText("Projection"), { target: { value: "tsne" } });
    expect((dialog.getByLabelText(/perplexity/) as HTMLInputElement).value).toBe("5");
    fireEvent.change(dialog.getByLabelText("Clustering method"), { target: { value: "hdbscan" } });
    expect(dialog.getByText("Different projection, different clusters")).toBeInTheDocument();
    fireEvent.click(dialog.getByRole("button", { name: "Recalculate" }));
    await waitFor(() => expect(runs()).toHaveLength(2));
    expect(runs()[1]).toMatchObject({ options: { projection: "tsne", preset: "local", clustering: "hdbscan" } });
    await waitFor(() => expect(screen.getByTestId("cluster-basis")).toHaveTextContent("Density-based, HDBSCAN (on projection). Different projection, different clusters"));
  });

  // spec: INTEG-186
  // spec: INTEG-188
  it("Segment und Embedding-Satz rechnen neu; die Satzwahl der Datei bleibt", async () => {
    await open();
    await screen.findByTestId("cluster-count");
    fireEvent.change(screen.getByLabelText("Segment"), { target: { value: "0" } });
    await waitFor(() => expect(runs().at(-1)!.options.segment).toBe(0));
    fireEvent.change(screen.getByLabelText("Embedding set"), { target: { value: "system:page-embedding|1|ollama|nomic-embed-text|768" } });
    await waitFor(() => expect(runs().at(-1)).toMatchObject({ options: { segment: 0 }, set: { model: "nomic-embed-text" } }));
    expect(core.calls.some((c) => c.cmd === "ai.semanticSelect")).toBe(false);
  });

  // spec: INTEG-186
  it("Tastatur: Bild ab wechselt den Punkt, das Menü blendet dessen Links ein; Links verschwinden mit ihrem Cluster", async () => {
    await open();
    await screen.findByTestId("cluster-count");
    const canvas = screen.getByRole("img", { name: /Content clusters/ });
    fireEvent.keyDown(canvas, { key: "PageDown" });
    expect(screen.getByTestId("cluster-point")).toHaveTextContent(/^https:\/\/shop\.test\/\S+ · Cluster 1$/);
    const links = async (name: string) => {
      fireEvent.keyDown(canvas, { key: "F10", shiftKey: true });
      fireEvent.click(await screen.findByRole("menuitem", { name }));
    };
    await links("Show Inlinks");
    await waitFor(() => expect(screen.getByTestId("cluster-links")).toHaveTextContent("Show Inlinks: 4. One more page is not in the diagram."));
    await links("Show Inlinks Within Cluster");
    await waitFor(() => expect(screen.getByTestId("cluster-links")).toHaveTextContent(/Within Cluster: 2$/));
    await links("Show Outlinks");
    await waitFor(() => expect(window.__osVizCluster!.links).toBe(3));
    fireEvent.click(legend().getByRole("button", { name: /^Cluster 1/ }));
    expect(window.__osVizCluster!.links).toBe(0);
  });

  // spec: INTEG-186
  it("Fortschritt mit Abbruch; Hinweise des Kerns in Worten", async () => {
    core.clusterMs = null;
    await open();
    const bar = await screen.findByRole("progressbar", { name: "Calculating the diagram" });
    await waitFor(() => expect(bar).toHaveAttribute("aria-valuenow", "40"));
    const cancelled = vi.spyOn(core, "invoke");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByText("Calculation cancelled.")).toBeInTheDocument();
    expect(cancelled).toHaveBeenCalledWith("op.cancel", { opId: "op-1" }, expect.anything());
    core.clusterMs = 1;
    fireEvent.click(screen.getByRole("button", { name: "Calculate again" }));
    await screen.findByTestId("cluster-count");
  });

  // spec: INTEG-180
  it("ohne Vektoren steht da, was zu tun ist; nichts wird gerechnet", async () => {
    core.clusterInfo = () => ({ ...clusterInfo(0), missing: "embeddings.vectors", sets: [] });
    await open();
    expect(await screen.findByText(/Compute the embeddings in the main window first/)).toBeInTheDocument();
    expect(runs()).toEqual([]);
    expect(document.querySelector('[data-empty-state="API_NOT_CONNECTED(embeddings)"]')).not.toBeNull();
  });

  // spec: INTEG-186
  it("Auswahl und Legende nennen die Grundlage auch auf Deutsch", async () => {
    await open();
    await screen.findByTestId("cluster-count");
    await act(async () => { await setLanguage("de"); });
    expect(screen.getByTestId("cluster-basis")).toHaveTextContent("k-means (auf den Vektoren)");
    fireEvent.click(screen.getByRole("button", { name: "Einstellungen …" }));
    const method = within(await screen.findByRole("dialog")).getByLabelText("Clusterverfahren") as HTMLSelectElement;
    expect([...method.options].map((o) => o.text)).toEqual(["k-means (auf den Vektoren)", "Dichtebasiert, HDBSCAN (auf der Projektion)"]);
  });
});

describe("Darstellung", () => {
  const result = clusterResult(100, CLUSTER_DEFAULTS);
  const options = { hidden: new Set<number>(), palette: "standard", colorBy: "cluster", dark: false, muted: "#777777" } as const;
  const state = { t: { k: 0.4, x: 20, y: 20 }, width: 600, height: 500, showLabels: false, highlights: new Set<number>(), current: null, hovered: null };

  // spec: INTEG-186
  it("SVG enthält nur sichtbare Gruppen: Punkte, Nummern und Legende", () => {
    const svg = (hidden: Set<number>) => {
      const rows = result.clusters.filter((c) => !hidden.has(c.id)).map((c) => ({ look: lookOf(c.id, "standard", false, "#777777"), text: `Cluster ${c.id} <b>` }));
      const text = clusterPainter(rows, "k-means").svg(clusterScene(result, { ...options, hidden }), state, DEFAULT_STYLE);
      const doc = new DOMParser().parseFromString(text, "image/svg+xml");
      expect(doc.querySelector("parsererror")).toBeNull();
      return { points: doc.querySelectorAll(".point").length, numbers: doc.querySelectorAll(".number").length, entries: doc.querySelectorAll(".entry").length };
    };
    expect(svg(new Set([-1]))).toEqual({ points: 95, numbers: 4, entries: 4 });
    expect(svg(new Set([-1, 2]))).toEqual({ points: 65, numbers: 3, entries: 3 });
  });

  // spec: INTEG-186
  it("Ausblenden verschiebt keinen Punkt; Gruppen unterscheiden sich nie nur in der Farbe", () => {
    const all = clusterScene(result, options);
    const some = clusterScene(result, { ...options, hidden: new Set([1]) });
    for (const n of some.nodes) expect(n).toEqual(all.nodes[all.index.get(n.id)!]);
    for (const [palette, count] of [["standard", 24], ["colorblind", 18]] as const) {
      const looks = Array.from({ length: count }, (_, i) => lookOf(i + 1, palette, false, "#777777"));
      expect(new Set(looks.map((l) => `${l.color}${l.shape}`)).size).toBe(count);
      // Nebeneinanderliegende Nummern haben im Schema für Farbfehlsichtige sichere Farben oder verschiedene Formen.
      expect(new Set(looks.map((l) => l.shape)).size).toBe(6);
    }
    expect(lookOf(-1, "standard", false, "#777777")).toEqual({ color: "#777777", shape: "circle", hollow: true });
  });

  // spec: INTEG-186
  it("Legende, Suche und Tastaturfolge als reine Funktionen", () => {
    const ids = [1, 2, 3];
    expect([...toggleCluster(new Set(), ids, 2, false)]).toEqual([2]);
    expect([...toggleCluster(new Set([2]), ids, 2, false)]).toEqual([]);
    expect([...toggleCluster(new Set(), ids, 2, true)]).toEqual([1, 3]);
    expect([...toggleCluster(new Set([1, 3]), ids, 2, true)]).toEqual([]);
    const scene = clusterScene(result, options);
    expect(searchPoints(scene, "  ").matches).toEqual([]);
    expect(searchPoints(scene, "SHOP.test").matches).toHaveLength(100);
    const first = neighbourPoint(result, new Set(), null, 1)!;
    expect(result.cluster[first - 1]).toBe(1);
    const last = neighbourPoint(result, new Set(), first, -1)!;
    expect(result.cluster[last - 1]).toBe(-1);
    expect(neighbourPoint(result, new Set(result.clusters.map((c) => c.id)), null, 1)).toBeNull();
  });

  // spec: INTEG-189
  it("Parameter kommen aus der Voreinstellung, bis einer geändert wird", () => {
    const info = clusterInfo(10);
    const global = { ...CLUSTER_DEFAULTS, preset: "global" } as const;
    expect(paramsOf(global, info)).toEqual({ nNeighbors: 50, minDist: 0.5, perplexity: 50 });
    const own = withParam(global, info, { minDist: 0.2 });
    expect([own.preset, paramsOf(own, info)]).toEqual(["custom", { nNeighbors: 50, minDist: 0.2, perplexity: 50 }]);
  });
});

// spec: UI-101
// spec: UI-004 [M4]
it("Menüeintrag nur mit eingeschalteter KI; eigene Fensterart ohne Wurzel", () => {
  const has = (aiEnabled: boolean) => JSON.stringify(mainMenuContributions({ recent: [], mode: "spider", mcpRunning: false, mcpAutostart: false, aiEnabled })).includes("viz.contentCluster");
  expect([has(true), has(false)]).toEqual([true, false]);
  expect([isWindowKind("contentCluster"), layoutOf("contentCluster")]).toEqual([true, "cluster"]);
});
