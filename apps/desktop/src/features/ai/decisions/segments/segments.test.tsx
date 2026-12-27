// M4-D04: „Segmente aus Frage erzeugen…“ (08 AI-040) gegen MockCore.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { SegmentDef } from "../../../../ipc/gen/SegmentDef";
import { MockCore } from "../../../../ipc/transport/mock";
import type { FilterCountRow } from "../../../../ipc/gen/FilterCountRow";
import { appendSegments, definitionValues, valueOptions } from "./model";
import { SegmentsFromQuestion } from "./SegmentsFromQuestion";
import pageType from "../../../../../../../resources/ai/questions/library/page-type.question.json";

const count = (id: string, n: number) => ({ tab: "AI Decisions", filter: { id, labelTemplate: id, params: {}, count: n, state: "ready" } }) as unknown as FilterCountRow;
const COUNTS = [count("AI Page Type: product", 5), count("AI Page Type: article", 6), count("AI Page Type: media", 0), count("AI YMYL: True", 3), count("AI YMYL: False", 7)];
const SHOP: SegmentDef = { id: "s1", name: "Shop", color: "#336699", order: 0, rules: { kind: "group", op: "or", children: [] } };

let core: MockCore;
let saved: SegmentDef[] | null;
let calls: string[];

beforeEach(async () => {
  core = new MockCore();
  saved = null;
  calls = [];
  const track = (name: string, f: (args: unknown) => unknown) => core.handlers.set(name, (args) => { calls.push(name); return f(args); });
  track("config.get", () => ({ schemaVersion: 1, generator: "test", config: { ai: { enabled: true, active_questions: ["page-type"], questions: [] } } }));
  track("catalog.filterCounts", () => ({ version: 1, filters: COUNTS }));
  track("segment.list", () => [SHOP]);
  track("segment.save", (args) => { saved = (args as { segments: SegmentDef[] }).segments; return { invalidatedSteps: [] }; });
  track("segment.reassign", () => ({ opId: "op-1", labelKey: "segment-reassign", cancellable: true }));
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); });

describe("Werte und Segmente", () => {
  // spec: AI-040 [M4]
  it("bietet nur Werte mit mindestens einer URL an, Zähler wie der Filterzähler", () => {
    const q = { id: "page-type", name: "AI Page Type", type: "choice" } as never;
    expect(valueOptions(q, definitionValues(pageType), COUNTS).map((o) => [o.name, o.count])).toEqual([["AI Page Type: product", 5], ["AI Page Type: article", 6]]);
  });

  // spec: AI-040 [M4]
  it("benennt true ohne Zusatz und schreibt die Regel auf die Spalte der Frage", () => {
    const q = { id: "ymyl", name: "AI YMYL", type: "predicate" } as never;
    const options = valueOptions(q, [], COUNTS);
    expect(options.map((o) => o.name)).toEqual(["AI YMYL", "AI YMYL: false"]);
    const plan = appendSegments([SHOP], [options[0]!]);
    expect(plan.segments.map((s) => [s.name, s.order])).toEqual([["Shop", 0], ["AI YMYL", 1]]);
    expect(JSON.stringify(plan.segments[1]!.rules)).toContain('{"kind":"cond","column":"AI YMYL","op":"equals","value":"true"}');
  });

  // spec: AI-040 [M4]
  it("überschreibt kein vorhandenes Segment gleichen Namens", () => {
    const plan = appendSegments([{ ...SHOP, name: "AI Page Type: Product" }], [{ value: "product", name: "AI Page Type: product", column: "AI Page Type", count: 5 }]);
    expect(plan.added).toEqual([]);
    expect(plan.skipped).toEqual(["AI Page Type: product"]);
  });
});

describe("Dialog", () => {
  // spec: AI-040 [M4]
  it("legt die gewählten Werte am Ende der Liste an und ordnet neu zu", async () => {
    render(<SegmentsFromQuestion />);
    fireEvent.click(screen.getByRole("button", { name: "Create segments from question…" }));
    fireEvent.click(await screen.findByRole("checkbox", { name: "AI Page Type: article (6 URLs)" }));
    expect(screen.queryByRole("checkbox", { name: /media/ })).toBeNull();
    expect(screen.getByText(/Existing segments take precedence/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Create segments" }));
    await waitFor(() => expect(screen.getByText("1 segment created.")).toBeTruthy());
    expect(saved?.map((s) => s.name)).toEqual(["Shop", "AI Page Type: product"]);
    expect(calls.indexOf("segment.reassign")).toBeGreaterThan(calls.indexOf("segment.save"));
  });
});
