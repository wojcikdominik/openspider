// M4-M01: Ansicht „Audit und Maßnahmenplan“ (08 AI-106, AI-107). Fixture: MockCore mit `ai.audit*` in der Form des Kerns
// (`crates/os-app/src/commands/ai_audit.rs`).
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError, localError } from "../../../ipc/errors";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { allMenuContributions } from "../../../ui/menu/registry";
import { setAiPreview } from "../preview";
import { AiAuditHost, openAiAudit, useAiAudit } from "./AuditHost";
import { AuditBody } from "./AuditView";
import type { AuditState, Plan } from "./api";

type Args = Record<string, unknown>;
let core: MockCore;
let calls: { name: string; args: Args }[];
let state: AuditState;

const plan: Plan = {
  options: { language: "de", scope: "top20", audience: "implementation", segment: null, examples: true },
  language: "de",
  title: "Maßnahmenplan",
  fileName: "ai_action_plan",
  blocks: [
    { section: "Maßnahmen" },
    { subsection: [{ text: "1. <img src=x onerror=alert(1)>" }] },
    { paragraph: [{ number: { text: "1.237", key: "issues.page-titles-missing.count" } }, { text: " Seiten ohne Titel" }] },
    { list: { ordered: false, items: [[{ address: "https://www.example.com/a" }]] } },
    { table: { header: ["Bereich", "URLs"], rows: [[[{ text: "Summary" }], [{ number: { text: "9", key: "k" } }]]] } },
    { note: "Text geprüft" },
  ],
};
const named = (name: string) => calls.filter((c) => c.name === name).map((c) => c.args);
const plain = (el: Element) => el.textContent!.replace(/[\u2068\u2069]/g, "");

beforeEach(async () => {
  usePrefs.setState({ language: "de" });
  await setLanguage("de");
  core = new MockCore();
  calls = [];
  state = { segments: ["Shop"], plan: null };
  const on = (name: string, answer: (a: Args) => unknown) => core.handlers.set(name, (a: unknown) => {
    calls.push({ name, args: (a ?? {}) as Args });
    return answer((a ?? {}) as Args);
  });
  on("ai.auditGet", () => state);
  on("ai.auditExport", (a) => ({ path: a.path }));
  setClient(createClient(core.transport("ai-audit")));
  useSession.setState({ ops: {} });
});
afterEach(async () => {
  cleanup();
  useSession.setState({ crawl: null, ops: {} });
  await act(async () => {
    await setAiPreview(false);
    useAiAudit.setState({ open: false });
    usePrefs.setState({ language: "en" });
    await setLanguage("en");
  });
  setClient(null);
});

describe("Ansicht „Audit und Maßnahmenplan“", () => {
  // spec: AI-106
  it("bietet die Optionen an, Beispieladressen sind an, und ohne Plan gibt es keinen Export", async () => {
    render(<AuditBody />);
    expect(await screen.findByRole("button", { name: "Plan erstellen" })).toBeTruthy();
    expect((screen.getByRole("checkbox", { name: "Bis zu 5 Beispieladressen je Issue mitsenden" }) as HTMLInputElement).checked).toBe(true);
    expect(screen.getByText("Segment")).toBeTruthy();
    expect(document.querySelector("[data-ai-audit-export]")).toBeNull();
  });

  // spec: AI-106
  it("zeigt den Bericht als Text mit markierten Zahlen", async () => {
    state = { segments: [], plan };
    render(<AuditBody />);
    const report = await screen.findByRole("region", { name: "Maßnahmenplan" });
    expect(report.querySelector("img, a, script")).toBeNull();
    expect(report.textContent).toContain("1. <img src=x onerror=alert(1)>");
    expect(report.querySelector('[data-fact="issues.page-titles-missing.count"]')!.textContent).toBe("1.237");
    expect(report.querySelector("code")!.textContent).toBe("https://www.example.com/a");
    expect(report.querySelectorAll("tbody td")).toHaveLength(2);
    expect(screen.getByRole("button", { name: "Plan neu erstellen" })).toBeTruthy();
  });

  // spec: AI-107
  it("exportiert mit Logo und Farbe", async () => {
    state = { segments: [], plan };
    render(<AuditBody />);
    fireEvent.change(await screen.findByLabelText("Logo (PNG oder SVG)"), { target: { value: "logo.png" } });
    fireEvent.change(screen.getByLabelText("Farbe der Überschriften"), { target: { value: "#1A2B3C" } });
    fireEvent.click(screen.getByRole("button", { name: "Exportieren…" }));
    const field = (await screen.findByLabelText("Pfad der Exportdatei")) as HTMLInputElement;
    expect(field.placeholder).toBe("ai_action_plan.html");
    fireEvent.change(field, { target: { value: "plan.html" } });
    fireEvent.click(screen.getByRole("button", { name: "Datei schreiben" }));
    await waitFor(() => expect(plain(document.querySelector('[data-ai-audit-message="export"]')!)).toBe("Gespeichert: plan.html"));
    expect(named("ai.auditExport")).toEqual([{ format: "html", logoPath: "logo.png", headingColor: "#1A2B3C", path: "plan.html" }]);
  });

  // spec: AI-107
  it("nennt fehlendes Chromium verständlich", async () => {
    state = { segments: [], plan };
    core.handlers.set("ai.auditExport", () => { throw new IpcError({ ...localError("Unsupported", "err-ai-audit-pdf-chromium"), detail: "err-chromium-missing: /x" }); });
    render(<AuditBody />);
    fireEvent.click(await screen.findByRole("button", { name: "Exportieren…" }));
    fireEvent.change(await screen.findByLabelText("Pfad der Exportdatei"), { target: { value: "plan.pdf" } });
    fireEvent.click(screen.getByRole("button", { name: "Datei schreiben" }));
    const text = (await screen.findByRole("alert")).textContent;
    expect(text).toContain("Für PDF wird Chromium gebraucht.");
    expect(text).not.toContain("/x");
  });

  // spec: AI-106
  it("bietet Menüeintrag und Dialog nur mit eingeschalteter KI an", async () => {
    render(<AiAuditHost />);
    const items = () => allMenuContributions().flatMap((c) => c.items).filter((i) => "id" in i && i.id === "view.aiAudit");
    expect(items()).toHaveLength(0);
    await act(async () => { await setAiPreview(true); });
    expect(items()).toHaveLength(1);
    act(() => openAiAudit());
    expect(await screen.findByRole("dialog", { name: "Audit und Maßnahmenplan" })).toBeTruthy();
  });

  // spec: UI-120
  it("hat dieselben Schlüssel in beiden Sprachen", () => {
    const keys = (lang: string) => readFileSync(resolve(import.meta.dirname, `i18n/${lang}.ftl`), "utf8").split("\n").map((l) => l.split(" = ")[0]);
    expect(keys("de")).toEqual(keys("en"));
  });
});
