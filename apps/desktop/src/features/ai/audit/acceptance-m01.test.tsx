// Unabhängige Abnahme M4-M01 (Oberfläche): Optionen, Reihenfolge Einwilligung → Kosten → Lauf, Bericht als reiner Text, Export.
// Erwartungen ausschließlich aus 08 AI-106 (Eingaben/Konfiguration, „Beispieladressen mitsenden“ Standard an, Reihenfolge und
// Zahlen von OpenSpider), AI-107 (Format, Logo, Farbe, Dateiname) und AI-018 (ohne Bestätigung kein Request). Der Kern ist eine
// Attrappe; Zahlen, Dateien und Requests prüfen die Rust-Abnahmetests.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../consent/ConsentDialog", () => ({ requestConsent: vi.fn() }));
vi.mock("../cost/EstimateDialog", () => ({ requestCostConfirmation: vi.fn() }));

import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { localError } from "../../../ipc/errors";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { requestConsent } from "../consent/ConsentDialog";
import { requestCostConfirmation } from "../cost/EstimateDialog";
import { AuditBody } from "./AuditView";
import type { AuditDesktop, Block, Plan } from "./api";

const HOSTILE = `<script>window.__m01 = 1</script><img src=x onerror="window.__m01 = 1"> [Klick](https://evil.example/)`;
const ADDRESS = `http://m01.example/a|b?q="><script>alert(1)</script>`;

const blocks: Block[] = [
  { section: "Maßnahmen" },
  { subsection: [{ text: `1. Zuerst ${HOSTILE}` }] },
  { paragraph: [{ text: "Betrifft " }, { number: { text: "1.234", key: "issues.h1-missing.count" } }, { text: " Adressen" }] },
  { list: { ordered: false, items: [[{ address: ADDRESS }], [{ address: "javascript:alert(1)" }]] } },
  { table: { header: ["Segment", "URLs"], rows: [[[{ text: HOSTILE }], [{ number: { text: "7", key: "segments.0.urls" } }]]] } },
  { subsection: [{ text: "2. Danach" }] },
  { note: "Text geprüft" },
];
const plan: Plan = {
  options: { language: "de", scope: "top20", audience: "implementation", segment: null, examples: true },
  language: "de",
  title: "Maßnahmenplan",
  blocks,
  fileName: "ai_action_plan",
};

let core: MockCore;
let calls: { cmd: string; args: unknown }[];
let current: Plan | null;

function on(cmd: string, reply: (args: unknown) => unknown) {
  core.handlers.set(cmd, (args) => {
    calls.push({ cmd, args });
    return reply(args);
  });
}
const of = (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args as Record<string, unknown>);

beforeEach(async () => {
  vi.clearAllMocks();
  vi.mocked(requestConsent).mockResolvedValue(true);
  vi.mocked(requestCostConfirmation).mockResolvedValue(true);
  calls = [];
  current = null;
  core = new MockCore();
  on("ai.auditGet", () => ({ segments: ["Blog", "all"], plan: current }));
  on("ai.auditPlan", () => null);
  on("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 5_000_000, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  on("ai.auditRun", () => {
    throw localError("InvalidInput", "err-ai-run-interrupted");
  });
  on("ai.auditExport", (args) => ({ path: (args as { path: string }).path }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "de", languageSetting: "de" });
  await act(async () => {
    await setLanguage("de");
  });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

/** Dateiauswahl der App; `path` ist die Wahl im Speichern-Dialog. */
function desktop(path: string | null): AuditDesktop & { save: ReturnType<typeof vi.fn> } {
  return { openLogo: () => Promise.resolve(null), save: vi.fn(() => Promise.resolve(path)) };
}

async function open(d: AuditDesktop = desktop(null)) {
  const view = render(<AuditBody desktop={d} />);
  await screen.findByRole("checkbox", { name: /Beispieladressen/ });
  return view;
}

async function choose(label: RegExp, option: RegExp) {
  fireEvent.click(screen.getByRole("button", { name: label }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

describe("Optionen", () => {
  // spec: AI-106 [M4]
  it("„Beispieladressen mitsenden“ ist an, und die Vorgaben gehen vollständig an den Kern", async () => {
    await open();
    expect((screen.getByRole("checkbox", { name: /Beispieladressen/ }) as HTMLInputElement).checked).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Plan erstellen" }));
    await waitFor(() => expect(of("ai.auditRun")).toHaveLength(1));
    expect(of("ai.auditPlan")[0]).toMatchObject({ examples: true, segment: null, language: "de" });
  });

  // spec: AI-106 [M4]
  it("Sprache, Umfang, Zielgruppe, Segment und Beispieladressen sind wählbar", async () => {
    await open();
    await choose(/Sprache/, /Englisch/);
    await choose(/Umfang/, /10/);
    await choose(/Zielgruppe/, /Management/);
    await choose(/Segment/, /^Blog$/);
    fireEvent.click(screen.getByRole("checkbox", { name: /Beispieladressen/ }));
    fireEvent.click(screen.getByRole("button", { name: "Plan erstellen" }));
    await waitFor(() => expect(of("ai.auditRun")).toHaveLength(1));
    expect(of("ai.auditPlan").at(-1)).toEqual({ language: "en", scope: "top10", audience: "management", segment: "Blog", examples: false });
  });

  // spec: AI-106 [M4]
  it("ein Segment mit dem Namen „all“ ist nicht der ganze Crawl", async () => {
    await open();
    await choose(/Segment/, /^all$/);
    fireEvent.click(screen.getByRole("button", { name: "Plan erstellen" }));
    await waitFor(() => expect(of("ai.auditRun")).toHaveLength(1));
    expect(of("ai.auditPlan").at(-1)).toMatchObject({ segment: "all" });
  });
});

describe("Lauf", () => {
  // spec: AI-018 [M4]
  // spec: AI-012 [M4]
  it("ohne Einwilligung oder ohne Kostenbestätigung startet kein Lauf", async () => {
    vi.mocked(requestConsent).mockResolvedValue(false);
    await open();
    fireEvent.click(screen.getByRole("button", { name: "Plan erstellen" }));
    await waitFor(() => expect(requestConsent).toHaveBeenCalledTimes(1));
    await screen.findByText(/nichts gesendet/);
    expect(requestCostConfirmation).not.toHaveBeenCalled();
    vi.mocked(requestConsent).mockResolvedValue(true);
    vi.mocked(requestCostConfirmation).mockResolvedValue(false);
    fireEvent.click(screen.getByRole("button", { name: "Plan erstellen" }));
    await waitFor(() => expect(requestCostConfirmation).toHaveBeenCalledTimes(1));
    await screen.findByText(/nichts gesendet/);
    expect(of("ai.auditRun")).toHaveLength(0);
  });

  // spec: AI-012 [M4]
  it("der Voranschlag nennt die Aufgabe audit-summary", async () => {
    await open();
    fireEvent.click(screen.getByRole("button", { name: "Plan erstellen" }));
    await waitFor(() => expect(requestCostConfirmation).toHaveBeenCalledTimes(1));
    expect(vi.mocked(requestCostConfirmation).mock.calls[0][0]).toMatchObject({ tasks: ["audit-summary"] });
  });
});

describe("Bericht", () => {
  // spec: AI-106 [M4]
  it("zeigt Texte des Modells und Adressen nur als Text", async () => {
    current = plan;
    const { container } = await open();
    const report = screen.getByRole("region", { name: "Maßnahmenplan" });
    expect(report.textContent).toContain(HOSTILE);
    expect(report.textContent).toContain(ADDRESS);
    expect(container.querySelectorAll("script, img, iframe, a[href]")).toHaveLength(0);
    expect((window as unknown as { __m01?: number }).__m01).toBeUndefined();
  });

  // spec: AI-106 [M4]
  it("behält Reihenfolge, Zahlen, Hinweis und Sprache des Plans", async () => {
    current = { ...plan, language: "en" };
    await open();
    const report = screen.getByRole("region", { name: "Maßnahmenplan" });
    const text = report.textContent ?? "";
    expect(text.indexOf("1. Zuerst")).toBeLessThan(text.indexOf("2. Danach"));
    expect(text).toContain("Betrifft 1.234 Adressen");
    expect(within(report).getByText("Text geprüft")).toBeTruthy();
    expect(within(report).getAllByRole("columnheader").map((h) => h.textContent)).toEqual(["Segment", "URLs"]);
    expect(report.closest("[lang]")?.getAttribute("lang")).toBe("en");
  });
});

describe("Export", () => {
  // spec: AI-107 [M4]
  // spec: OUT-008 [M4]
  it.each([
    ["HTML", "html", "ai_action_plan.html"],
    ["PDF", "pdf", "ai_action_plan.pdf"],
    ["DOCX", "docx", "ai_action_plan.docx"],
    ["Markdown", "markdown", "ai_action_plan.md"],
    ["audit-facts.json", "facts", "audit-facts.json"],
  ])("%s: Format und vorgeschlagener Name", async (label, format, name) => {
    current = plan;
    const target = `/tmp/m01/${name}`;
    const d = desktop(target);
    await open(d);
    await choose(/Format/, new RegExp(label.replace(".", "\\.")));
    fireEvent.click(screen.getByRole("button", { name: "Exportieren…" }));
    await waitFor(() => expect(of("ai.auditExport")).toHaveLength(1));
    expect(d.save.mock.calls[0][1]).toBe(name);
    expect(of("ai.auditExport")[0]).toMatchObject({ format, path: target });
    await screen.findByText((text) => text.includes(target));
  });

  // spec: AI-107 [M4]
  it("Logo und Farbe gehen an den Kern; Abbruch im Dialog schreibt nichts", async () => {
    current = plan;
    const d = desktop(null);
    await open(d);
    fireEvent.change(screen.getByRole("textbox", { name: /Logo/ }), { target: { value: "/tmp/m01/logo.png" } });
    fireEvent.change(screen.getByRole("textbox", { name: /Farbe/ }), { target: { value: "#12AB9F" } });
    fireEvent.click(screen.getByRole("button", { name: "Exportieren…" }));
    await waitFor(() => expect(d.save).toHaveBeenCalledTimes(1));
    expect(of("ai.auditExport")).toHaveLength(0);
    d.save.mockResolvedValue("/tmp/m01/plan.html");
    fireEvent.click(screen.getByRole("button", { name: "Exportieren…" }));
    await waitFor(() => expect(of("ai.auditExport")).toHaveLength(1));
    expect(of("ai.auditExport")[0]).toMatchObject({ logoPath: "/tmp/m01/logo.png", headingColor: "#12AB9F" });
  });

  // spec: AI-107 [M4]
  it("fehlt Chromium, nennt die Meldung den Grund", async () => {
    current = plan;
    on("ai.auditExport", () => {
      throw localError("Unsupported", "err-ai-audit-pdf-chromium");
    });
    await open(desktop("/tmp/m01/plan.pdf"));
    await choose(/Format/, /PDF/);
    fireEvent.click(screen.getByRole("button", { name: "Exportieren…" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/Chromium/);
  });
});
