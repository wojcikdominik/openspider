// Unabhängige Abnahme M4-D04 (Oberfläche): „Segmente aus Frage erzeugen…“ – 08 AI-040. Soll nur aus der Spec: Auswahl der
// Werte, die mindestens einer URL zugeordnet sind (Zähler = Filterzähler, AI-037), Namen und Regeln wie im Beispiel („AI Page
// Type: product“ → Spalte = Wert, „AI YMYL“ → `true`), neue Segmente hinter allen vorhandenen.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { SegmentDef } from "../../../../ipc/gen/SegmentDef";
import { MockCore } from "../../../../ipc/transport/mock";
import { useSession } from "../../../../state/session";
import { SegmentsFromQuestion } from "./SegmentsFromQuestion";

const YMYL = { id: "ymyl", version: "1.0.0", name: "AI YMYL", type: "predicate", instructions: "Abnahmefrage", subject: "page", inputs: ["title"] };
const SHOP: SegmentDef = { id: "shop", name: "Shop", color: "#112233", order: 0, rules: { kind: "cond", column: "Address", op: "contains", value: "/shop/" } };

let core: MockCore;
let active: string[];
let counts: Record<string, number>;
let stored: SegmentDef[];

beforeEach(async () => {
  core = new MockCore();
  active = ["page-type"];
  stored = [SHOP];
  counts = { "AI Page Type: product": 5, "AI Page Type: category": 3, "AI Page Type: article": 0, "AI YMYL: True": 2, "AI YMYL: False": 0 };
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "d04", config: { ai: { enabled: true, active_questions: active, questions: [YMYL] } } }));
  core.handlers.set("catalog.filterCounts", () => ({ filters: Object.entries(counts).map(([id, count]) => ({ tab: "AI Decisions", filter: { id, label: id, count } })) }));
  core.handlers.set("segment.list", () => structuredClone(stored));
  core.handlers.set("segment.save", (a) => {
    stored = (a as { segments: SegmentDef[] }).segments;
    return { invalidatedSteps: [] };
  });
  core.handlers.set("segment.reassign", () => ({ opId: "seg-1", labelKey: "segments", cancellable: true }));
  setClient(createClient(core.transport("main")));
  useSession.setState({ crawl: { crawlId: "c-d04" } as never, ops: {} });
  await act(async () => {
    await setLanguage("en");
  });
});
afterEach(() => {
  cleanup();
  setClient(null);
});

async function open() {
  render(<SegmentsFromQuestion />);
  fireEvent.click(screen.getByRole("button", { name: "Create segments from question…" }));
  return screen.findByRole("dialog");
}
const create = (dialog: HTMLElement) => within(dialog).getByRole("button", { name: "Create segments" });

/** Bedingungen eines Segments ohne die Gruppenhülle. */
function conditions(rules: SegmentDef["rules"]): unknown[] {
  return rules.kind === "group" ? rules.children.flatMap(conditions) : [{ column: rules.column, op: rules.op, value: rules.value }];
}

// spec: AI-040 [M4]
// spec: AI-037 [M4]
// acceptance: independent
it("bietet nur Werte mit mindestens einer URL an und nennt den Filterzähler", async () => {
  const dialog = await open();
  const boxes = await within(dialog).findAllByRole("checkbox");
  expect(boxes).toHaveLength(2);
  const text = (value: string) => dialog.querySelector(`[data-value="${value}"]`)!.textContent;
  expect(text("product")).toMatch(/AI Page Type: product.*5/);
  expect(text("category")).toMatch(/AI Page Type: category.*3/);
  expect(dialog.textContent).not.toContain("article");
});

// spec: AI-040 [M4]
// spec: CRAWL-134
// acceptance: independent
it("legt je gewähltem Wert ein Segment hinter „Shop“ an und ordnet neu zu", async () => {
  const dialog = await open();
  await within(dialog).findAllByRole("checkbox");
  fireEvent.click(create(dialog));
  await waitFor(() => expect(core.calls.some((c) => c.cmd === "segment.reassign")).toBe(true));
  const list = [...stored].sort((a, b) => a.order - b.order);
  expect(list[0]).toMatchObject({ id: "shop", name: "Shop", rules: SHOP.rules });
  expect(list.slice(1).map((s) => [s.name, conditions(s.rules)]).sort()).toEqual([
    ["AI Page Type: category", [{ column: "AI Page Type", op: "equals", value: "category" }]],
    ["AI Page Type: product", [{ column: "AI Page Type", op: "equals", value: "product" }]],
  ]);
  expect(new Set(list.map((s) => s.order)).size).toBe(3);
});

// spec: AI-040 [M4]
// acceptance: independent
it("abgewählte Werte bekommen kein Segment; ohne Auswahl wird nichts angelegt", async () => {
  const dialog = await open();
  const boxes = await within(dialog).findAllByRole("checkbox");
  for (const b of boxes) fireEvent.click(b);
  expect(create(dialog)).toBeDisabled();
  fireEvent.click(within(dialog.querySelector('[data-value="category"]') as HTMLElement).getByRole("checkbox"));
  fireEvent.click(create(dialog));
  await waitFor(() => expect(core.calls.some((c) => c.cmd === "segment.save")).toBe(true));
  expect(stored.map((s) => s.name)).toEqual(["Shop", "AI Page Type: category"]);
});

// spec: AI-040 [M4]
// acceptance: independent
it("Predicate-Frage: Segment „AI YMYL“ mit dem Wert `true`", async () => {
  active = ["ymyl"];
  const dialog = await open();
  expect(await within(dialog).findAllByRole("checkbox")).toHaveLength(1);
  fireEvent.click(create(dialog));
  await waitFor(() => expect(stored).toHaveLength(2));
  expect(stored[1]!.name).toBe("AI YMYL");
  expect(conditions(stored[1]!.rules)).toEqual([{ column: "AI YMYL", op: "equals", value: "true" }]);
});

// spec: AI-040 [M4]
// acceptance: independent
it("ohne Antworten gibt es nichts zu erzeugen", async () => {
  counts = {};
  const dialog = await open();
  await within(dialog).findByRole("status");
  expect(within(dialog).queryAllByRole("checkbox")).toEqual([]);
  expect(create(dialog)).toBeDisabled();
});
