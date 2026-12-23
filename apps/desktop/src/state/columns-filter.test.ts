// Spalten des Elements direkt nach der Adresse, wenn ein Elementfilter der KI-Vorschläge gewählt ist (08 AI-070, AI-073).
import { describe, expect, it } from "vitest";
import type { ColumnMeta } from "../ipc/gen/ColumnMeta";
import { columnsForFilter, exportColumns, normalizeColumns, storedColumns } from "./columns";

const KEYS = ["Address", "Title 1", "Title Suggestion 1", "Accepted Title", "Meta Description 1", "Accepted Meta Description",
  "H1-1", "H1 Suggestion 1", "Accepted H1", "Alt Text", "Pages", "Alt Text Suggestion 1", "Accepted Alt Text", "Segment"];
const meta = KEYS.map((key) => ({ key, defaultVisible: true, defaultWidth: 100 }) as unknown as ColumnMeta);
const columns = normalizeColumns(meta);
const shown = (filter: string, from = columns) => columnsForFilter("AI Suggestions", filter, meta, from);

describe("Spalten je Elementfilter", () => {
  // spec: AI-070
  // spec: AI-073
  it("stellt die Spalten des gewählten Elements hinter die Adresse, die übrigen folgen", () => {
    expect(exportColumns(shown("Alt Text")).slice(0, 6)).toEqual(["Address", "Alt Text", "Pages", "Alt Text Suggestion 1", "Accepted Alt Text", "Title 1"]);
    expect(exportColumns(shown("H1")).slice(0, 5)).toEqual(["Address", "H1-1", "H1 Suggestion 1", "Accepted H1", "Title 1"]);
    expect(exportColumns(shown("Meta Descriptions")).slice(0, 4)).toEqual(["Address", "Meta Description 1", "Accepted Meta Description", "Title 1"]);
    expect(exportColumns(shown("Titles"))).toEqual(KEYS);
    expect(shown("All")).toBe(columns);
    expect(columnsForFilter("Internal", "Alt Text", meta, columns)).toBe(columns);
    expect(new Set(shown("Alt Text").map((c) => c.key)).size).toBe(columns.length);
  });

  // spec: UI-008
  it("lässt eine vom Nutzer gewählte Reihenfolge stehen, ausgeblendete Spalten ändern daran nichts", () => {
    const moved = normalizeColumns(meta, [...columns.slice(0, 1), columns[3], ...columns.slice(1, 3), ...columns.slice(4)]);
    expect(shown("Alt Text", moved)).toBe(moved);
    const hidden = columns.map((c) => (c.key === "Pages" ? { ...c, visible: false } : c));
    expect(exportColumns(shown("Alt Text", hidden)).slice(0, 3)).toEqual(["Address", "Alt Text", "Alt Text Suggestion 1"]);
  });

  // spec: INTEG-174
  it("stellt im Tab „AI“ die Ergebnisse der Prompts bei jedem Filter hinter die Adresse", () => {
    const base = ["Content Type", "Status Code", "Status", "Indexability", "Indexability Status"];
    const ai = (keys: string[]) => keys.map((key) => ({ key, defaultVisible: true, defaultWidth: 100 }) as unknown as ColumnMeta);
    const order = (keys: string[], filter: string) => exportColumns(columnsForFilter("AI", filter, ai(keys), normalizeColumns(ai(keys))));
    const results = ["Sprache", "Sprache Status"];
    for (const filter of ["All", "Errors", "Sprache"]) {
      expect(order(["Address", ...base, ...results, "Segment"], filter)).toEqual(["Address", ...results, ...base, "Segment"]);
    }
    expect(order(["Address", ...base, "Segment"], "All")).toEqual(["Address", ...base, "Segment"]);
    expect(order(["Address", ...base, ...results], "All")).toEqual(["Address", ...results, ...base]);
  });

  // spec: UI-008
  it("speichert eine neue Breite ohne die gezeigte Reihenfolge, eine verschobene Spalte mit ihr", () => {
    const view = shown("Alt Text");
    const wider = view.map((c) => (c.key === "Alt Text" ? { ...c, width: 300 } : c));
    const stored = storedColumns(columns, view, wider);
    expect(stored.map((c) => c.key)).toEqual(columns.map((c) => c.key));
    expect(stored.find((c) => c.key === "Alt Text")!.width).toBe(300);
    const dragged = [view[0], view[2], view[1], ...view.slice(3)];
    expect(storedColumns(columns, view, dragged)).toBe(dragged);
  });
});
