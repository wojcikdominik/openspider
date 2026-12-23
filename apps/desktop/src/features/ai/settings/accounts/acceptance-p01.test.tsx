// Unabhängige Abnahme P01 (Oberfläche), nur aus der Spec abgeleitet: 04 INTEG-161 (Nachtrag 22.12.2026: höchstens fünf
// Endpunkte, Prüfung je Feld, Bindung des Schlüssels an die Adresse, „Fähigkeiten prüfen“ nur auf Klick mit Kostenhinweis,
// Statustexte), INTEG-179 (Request-Timeout), AI-013 (Kostenvoranschlag ohne bekannten Preis), AI-018 (Hinweis auf
// unbekannte Bedingungen), Texte Deutsch und Englisch, Bedienung per Tastatur.
// Fixture: MockCore mit Handlern für `ai.accountsList` und `ai.accountsTest` (Operationen über `useSession().ops`).
// acceptance: independent
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { CmdError } from "../../../../ipc/gen/CmdError";
import { MockCore } from "../../../../ipc/transport/mock";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../../ui/tokens/theme";
import { AiDialogHost } from "../../cost/DialogHost";
import { showCostEstimate } from "../../cost/EstimateDialog";
import { setAiPreview } from "../../preview";
import type { CostEstimateView } from "../api";
import { AccountPanel } from "./AccountPanel";
import { AiAccounts } from "./AiAccounts";
import { useAccounts, type AccountView, type AccountsView, type CustomDefinition } from "./api";

const SECRET = "sk-TEST-P01-UI-geheim";

const definition = (id: string, over: Partial<CustomDefinition> = {}): CustomDefinition => ({
  id,
  name: `Gateway ${id}`,
  baseUrl: "https://a.compat.mock.test/v1",
  modelsPath: "/models",
  chatPath: "/chat/completions",
  embeddingsPath: "/embeddings",
  usesKey: true,
  keyHeader: "",
  headers: [{ name: "X-Tenant-Token", value: "", secret: true }],
  models: [
    {
      name: "m",
      stated: { text: null, structured: null, vision: null, embeddings: null },
      checked: { text: null, structured: null, vision: null, embeddings: null },
      checkedAt: null,
      maxOutputTokens: null,
      contextLength: null,
      limitParam: "max_tokens",
      billing: null,
      rpm: null,
    },
  ],
  concurrentRequests: null,
  timeoutSeconds: null,
  euStatement: false,
  unpricedRequestLimit: 1000,
  ...over,
});

const account = (d: CustomDefinition, over: Partial<AccountView> = {}, unencrypted = false): AccountView => ({
  provider: `custom:${d.id}`,
  state: "disconnected",
  error: null,
  key: { status: "present", source: "keychain", masked: "••••••••heim", envVar: null, message: null },
  modelCount: null,
  balance: null,
  serverUrl: null,
  defaultServerUrl: null,
  live: true,
  custom: {
    definition: d,
    origin: new URL(d.baseUrl).origin,
    host: new URL(d.baseUrl).host,
    loopback: new URL(d.baseUrl).hostname === "127.0.0.1",
    unencrypted,
    concurrentRequests: 2,
    timeoutSeconds: 120,
    models: [{ name: "m", text: true, structured: "none", vision: false, embeddings: false, billing: "unknown" }],
  },
  ...over,
});

const fixed = (provider: "anthropic" | "openai" | "openrouter" | "ollama" | "gemini"): AccountView => ({
  provider,
  state: "disconnected",
  error: null,
  key: { status: "missing", source: null, masked: null, envVar: null, message: null },
  modelCount: null,
  balance: null,
  serverUrl: null,
  defaultServerUrl: null,
  live: false,
});

const FIXED = (["anthropic", "openai", "openrouter", "ollama", "gemini"] as const).map(fixed);
const viewOf = (...custom: AccountView[]): AccountsView => ({ accounts: [...FIXED, ...custom], models: [], live: {} });

let core: MockCore;
let view: AccountsView;
/** Ergebnis der nächsten Aktion: neue Sicht oder Fehler. */
let result: { view?: AccountsView; error?: CmdError };
let seq = 0;

interface ActionArgs {
  action: string;
  create?: boolean;
  key?: string;
  model?: string;
  provider?: string;
  endpointDefinition?: CustomDefinition;
  secretHeaders?: Record<string, string>;
}
const actions = () => core.calls.filter((c) => c.cmd === "ai.accountsTest").map((c) => c.args as unknown as ActionArgs);

beforeEach(async () => {
  core = new MockCore();
  view = viewOf();
  result = {};
  core.handlers.set("ai.accountsList", () => structuredClone(view));
  core.handlers.set("ai.accountsTest", () => {
    const opId = `p01-op-${++seq}`;
    const { error } = result;
    const next = result.view ?? view;
    if (!error) view = next;
    setTimeout(() => {
      act(() => {
        useSession.setState((s) => ({
          ops: {
            ...s.ops,
            [opId]: {
              opId,
              labelKey: "op-ai-accounts",
              done: 1,
              total: 1,
              state: error ? "failed" : "done",
              result: (error ? null : structuredClone(next)) as never,
              error: error ?? null,
            },
          },
        }));
      });
    }, 0);
    return { opId, labelKey: "op-ai-accounts", cancellable: false };
  });
  setClient(createClient(core.transport("main")));
  useSession.setState({ ops: {} });
  useAccounts.setState({ view: null, error: null, pending: {} });
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "de", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setAiPreview(true);
    await setLanguage("de");
  });
});

afterEach(() => {
  cleanup();
  setClient(null);
});

const show = (v: AccountsView) => {
  view = v;
  act(() => useAccounts.setState({ view: structuredClone(v), error: null, pending: {} }));
};
const type = (label: string | RegExp, value: string, root: HTMLElement = document.body) =>
  fireEvent.change(within(root).getByLabelText(label), { target: { value } });
/** Taste auf dem fokussierten Element, wie über die Tastatur. */
function press(element: HTMLElement, key = "Enter") {
  act(() => element.focus());
  expect(document.activeElement).toBe(element);
  fireEvent.keyDown(element, { key });
  fireEvent.keyUp(element, { key });
}
/** Hinweise und Fehlertext, die ein Bildschirmleser zum Feld vorliest. */
const describedBy = (e: HTMLElement) =>
  (e.getAttribute("aria-describedby") ?? "")
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent ?? "")
    .join(" ")
    .trim();
const disabled = (e: HTMLElement) => (e as HTMLButtonElement).disabled || e.getAttribute("aria-disabled") === "true";
const status = (id: string) => screen.getByTestId(`ai-account-status-custom:${id}`).textContent;

// spec: INTEG-161
describe("INTEG-161 (2) Anzahl und Anlegen", () => {
  it("lässt höchstens fünf eigene Endpunkte zu und nennt den Grund (de/en)", async () => {
    const ids = ["a", "b", "c", "d", "e"];
    show(viewOf(...ids.slice(0, 4).map((i) => account(definition(i)))));
    render(<AiAccounts />);
    const add = () => screen.getByRole("button", { name: /Eigenen Endpunkt hinzufügen|Add custom endpoint/ });
    expect(disabled(add())).toBe(false);
    // Erst das Laden beim Öffnen abschließen, sonst überschreibt es den Stand mit fünf Endpunkten.
    await waitFor(() => expect(core.calls.some((c) => c.cmd === "ai.accountsList")).toBe(true));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    show(viewOf(...ids.map((i) => account(definition(i)))));
    await waitFor(() => expect(disabled(add())).toBe(true));
    expect(screen.getByText(/höchstens fünf/i)).toBeTruthy();
    await act(async () => {
      await setLanguage("en");
    });
    expect(disabled(add())).toBe(true);
    expect(screen.getByText(/five custom endpoints|at most five|up to five/i)).toBeTruthy();
  });

  it("stellt eigene Endpunkte mit Anzeigenamen hinter die festen Anbieter", () => {
    show(viewOf(account(definition("a")), account(definition("b"))));
    render(<AiAccounts />);
    const names = screen.getAllByRole("tab").map((t) => t.textContent ?? "");
    expect(names).toHaveLength(7);
    expect(names[5]).toContain("Gateway a");
    expect(names[6]).toContain("Gateway b");
  });

  it("legt einen Endpunkt nur mit der Tastatur an; Schlüssel gehen genau einmal an den Kern und stehen nie im DOM", async () => {
    show(viewOf());
    render(<AiAccounts />);
    press(screen.getByRole("button", { name: /Eigenen Endpunkt hinzufügen/ }));
    const dialog = await screen.findByRole("dialog");
    type("Anzeigename", "Mein Gateway", dialog);
    type("Kennung", "mein-gw", dialog);
    type("Basis-URL", "https://a.compat.mock.test/v1", dialog);
    const uses = within(dialog).getByRole("checkbox", { name: /verlangt einen API-Schlüssel/ });
    act(() => uses.focus());
    fireEvent.click(uses);
    const key = within(dialog).getByLabelText("API-Schlüssel des Endpunkts") as HTMLInputElement;
    expect(key.type).toBe("password");
    fireEvent.change(key, { target: { value: SECRET } });
    expect(actions()).toHaveLength(0);
    result = { view: viewOf(account(definition("mein-gw", { name: "Mein Gateway" }))) };
    press(within(dialog).getByRole("button", { name: "Endpunkt anlegen" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(actions()).toHaveLength(1);
    const sent = actions()[0];
    expect(sent.action).toBe("saveEndpoint");
    expect(sent.create).toBe(true);
    expect(sent.key).toBe(SECRET);
    expect(sent.endpointDefinition).toMatchObject({ id: "mein-gw", name: "Mein Gateway", baseUrl: "https://a.compat.mock.test/v1", usesKey: true });
    expect(JSON.stringify(sent.endpointDefinition)).not.toContain(SECRET);
    expect(document.body.innerHTML).not.toContain(SECRET);
    // Danach ist der neue Endpunkt gewählt.
    await waitFor(() => expect(status("mein-gw")).toBe("Nicht verbunden"));
  });
});

// spec: INTEG-161
// spec: INTEG-179
describe("INTEG-161 (4), (6), (13) Prüfung je Feld", () => {
  const FIELDS: [path: string, label: string, code: string][] = [
    ["name", "Anzeigename", "name-length"],
    ["baseUrl", "Basis-URL", "url-userinfo"],
    ["baseUrl", "Basis-URL", "url-scheme"],
    ["baseUrl", "Basis-URL", "url-query"],
    ["baseUrl", "Basis-URL", "url-fragment"],
    ["baseUrl", "Basis-URL", "url-invalid"],
    ["keyHeader", "Header des Schlüssels", "header-invalid"],
    ["modelsPath", "Pfad der Modellliste", "path-host"],
    ["chatPath", "Pfad für Chat Completions", "path-empty"],
    ["embeddingsPath", "Pfad für Embeddings", "path-host"],
    ["concurrentRequests", "Gleichzeitige Anfragen", "range"],
    ["timeoutSeconds", "Request-Timeout (Sekunden)", "range"],
    ["unpricedRequestLimit", "Höchstzahl der Requests ohne Preis je Lauf", "range"],
    ["headers.0", "Name des Headers 1", "header-duplicate"],
  ];

  it.each(FIELDS)("zeigt die Ablehnung von %s am Feld „%s“ (%s)", async (path, label, code) => {
    show(viewOf(account(definition("gw"))));
    render(<AccountPanel provider="custom:gw" />);
    document.querySelectorAll("details").forEach((d) => (d.open = true));
    type("Anzeigename", "Geändert");
    const hint = describedBy(screen.getByLabelText(label));
    result = {
      error: {
        code: "InvalidInput",
        messageKey: "err-ai-endpoint-invalid",
        args: { issues: [{ path, message: code }] },
        field: path,
        detail: null,
        retryable: false,
      },
    };
    fireEvent.click(screen.getByRole("button", { name: "Änderungen speichern" }));
    const input = screen.getByLabelText(label);
    await waitFor(() => expect(input.getAttribute("aria-invalid")).toBe("true"));
    const text = describedBy(input);
    expect(text).not.toBe(hint);
    expect(text).not.toContain("ai-ep-invalid");
    // Nur dieses Feld ist markiert.
    expect(document.querySelectorAll('input[aria-invalid="true"]')).toHaveLength(1);
  });

  it("verwirft die Eingaben nach einer Ablehnung nicht", async () => {
    show(viewOf(account(definition("gw"))));
    render(<AccountPanel provider="custom:gw" />);
    type("Basis-URL", "ftp://b.compat.mock.test");
    type("API-Schlüssel des Endpunkts", SECRET);
    result = {
      error: { code: "InvalidInput", messageKey: "err-ai-endpoint-invalid", args: { issues: [{ path: "baseUrl", message: "url-scheme" }] }, field: "baseUrl", detail: null, retryable: false },
    };
    fireEvent.click(screen.getByRole("button", { name: "Änderungen speichern" }));
    await waitFor(() => expect(screen.getByLabelText("Basis-URL").getAttribute("aria-invalid")).toBe("true"));
    expect((screen.getByLabelText("Basis-URL") as HTMLInputElement).value).toBe("ftp://b.compat.mock.test");
    expect((screen.getByLabelText("API-Schlüssel des Endpunkts") as HTMLInputElement).value).toBe(SECRET);
  });

  it("bietet die Kennung nach dem Anlegen nicht mehr zur Eingabe an", () => {
    show(viewOf(account(definition("gw"))));
    render(<AccountPanel provider="custom:gw" />);
    expect(screen.queryByLabelText("Kennung")).toBeNull();
    expect(screen.getByText(/custom:gw/)).toBeTruthy();
  });

  it("nimmt höchstens zehn zusätzliche Header an", () => {
    const headers = Array.from({ length: 10 }, (_, i) => ({ name: `X-${i}`, value: "1", secret: false }));
    show(viewOf(account(definition("gw", { headers }))));
    render(<AccountPanel provider="custom:gw" />);
    document.querySelectorAll("details").forEach((d) => (d.open = true));
    expect(disabled(screen.getByText("Header hinzufügen").closest("button") as HTMLElement)).toBe(true);
  });

  // Der Wert darf nicht davon abhängen, ob zuerst der Name oder zuerst der Wert eingegeben wird.
  it.each([["Name zuerst"], ["Wert zuerst"]])("übergibt den geheimen Header-Wert: %s", async (order) => {
    show(viewOf(account(definition("gw", { headers: [] }))));
    render(<AccountPanel provider="custom:gw" />);
    document.querySelectorAll("details").forEach((d) => (d.open = true));
    fireEvent.click(screen.getByText("Header hinzufügen").closest("button") as HTMLElement);
    const value = screen.getByLabelText("Wert des Headers 1") as HTMLInputElement;
    expect(value.type).toBe("password");
    const steps = [() => type("Name des Headers 1", "X-Neu"), () => type("Wert des Headers 1", SECRET)];
    if (order === "Wert zuerst") steps.reverse();
    steps.forEach((s) => s());
    fireEvent.click(screen.getByRole("button", { name: "Änderungen speichern" }));
    await waitFor(() => expect(actions()).toHaveLength(1));
    const sent = actions()[0];
    expect(sent.endpointDefinition?.headers).toEqual([{ name: "X-Neu", value: "", secret: true }]);
    expect(sent.secretHeaders?.["X-Neu"]).toBe(SECRET);
  });
});

// spec: INTEG-161
describe("INTEG-161 (5), (7), (12) Hinweise und Status", () => {
  const states: [Partial<AccountView>, string, string][] = [
    [{ state: "connected" }, "Verbunden (Gateway gw)", "Connected (Gateway gw)"],
    [
      { state: "error", error: { kind: "origin-changed" }, key: { status: "origin-changed", source: null, masked: null, envVar: null, message: null } },
      "Fehler: Adresse geändert – Schlüssel erneut eingeben",
      "Error: ",
    ],
    [{ state: "error", error: { kind: "not-compatible" } }, "Fehler: Antwort ist nicht OpenAI-kompatibel", "Error: "],
    [{ state: "error", error: { kind: "models-not-found", message: "Not Found" } }, "Fehler: 404 Not Found", "Error: 404 Not Found"],
  ];

  it.each(states)("Status %#", async (over, de, en) => {
    show(viewOf(account(definition("gw"), over)));
    render(<AccountPanel provider="custom:gw" />);
    expect(status("gw")).toContain(de);
    if (over.error?.kind === "models-not-found") {
      expect(status("gw")).toContain("Pfad der Modellliste leeren und Modelle von Hand eintragen");
    }
    await act(async () => {
      await setLanguage("en");
    });
    expect(status("gw")).toContain(en);
    expect(status("gw")).not.toContain("ai-ep-");
    expect(status("gw")).not.toMatch(/Adresse|Antwort|Modellliste/);
  });

  it("warnt bei http ins private Netz, nicht bei Loopback und https", () => {
    const text = "Unverschlüsselt: Schlüssel und Seiteninhalte sind im lokalen Netz lesbar";
    show(viewOf(account(definition("gw", { baseUrl: "http://192.168.1.5:1234/v1" }), {}, true)));
    render(<AccountPanel provider="custom:gw" />);
    expect(screen.getByText(text)).toBeTruthy();
    for (const baseUrl of ["http://127.0.0.1:1234/v1", "https://a.compat.mock.test/v1"]) {
      cleanup();
      show(viewOf(account(definition("gw", { baseUrl }))));
      render(<AccountPanel provider="custom:gw" />);
      expect(screen.queryByText(text)).toBeNull();
    }
  });

  it("nennt mögliche Kosten, wenn „Verbinden“ ohne Modellliste einen Modell-Request sendet", () => {
    show(viewOf(account(definition("gw", { modelsPath: "" }))));
    render(<AccountPanel provider="custom:gw" />);
    expect(screen.getByText(/„Verbinden“.*Kosten/)).toBeTruthy();
    cleanup();
    show(viewOf(account(definition("gw"))));
    render(<AccountPanel provider="custom:gw" />);
    expect(screen.queryByText(/„Verbinden“.*Kosten/)).toBeNull();
  });
});

// spec: INTEG-161
describe("INTEG-161 (11), (15) Fähigkeiten prüfen und Löschen", () => {
  it("sendet nur auf Klick, einmal je Klick, und nennt vorher mögliche Kosten", async () => {
    show(viewOf(account(definition("gw"))));
    render(<AccountPanel provider="custom:gw" />);
    expect(screen.getByText(/kann beim Anbieter Kosten verursachen/)).toBeTruthy();
    expect(actions()).toHaveLength(0);
    press(screen.getByRole("button", { name: "Fähigkeiten prüfen" }));
    await waitFor(() => expect(actions()).toEqual([{ action: "checkCapabilities", provider: "custom:gw", model: "m" }]));
  });

  it("kennzeichnet eine eigene Angabe", () => {
    const d = definition("gw");
    d.models[0].stated.vision = false;
    d.models[0].checked.vision = true;
    show(viewOf(account(d)));
    render(<AccountPanel provider="custom:gw" />);
    expect(screen.getAllByText(/Vision.*eigene Angabe/).length).toBeGreaterThan(0);
    expect(screen.queryByText(/Embeddings.*eigene Angabe/)).toBeNull();
  });

  it("löscht erst nach Rückfrage, auch über die Tastatur", async () => {
    show(viewOf(account(definition("gw"))));
    render(<AccountPanel provider="custom:gw" />);
    press(screen.getByRole("button", { name: "Endpunkt löschen" }));
    const dialog = await screen.findByRole("dialog");
    expect(actions()).toHaveLength(0);
    press(within(dialog).getByRole("button", { name: "Endpunkt löschen" }));
    await waitFor(() => expect(actions()).toEqual([{ action: "removeEndpoint", provider: "custom:gw" }]));
  });
});

// spec: AI-012
// spec: AI-013
describe("AI-013 Kostenvoranschlag ohne bekannten Preis", () => {
  const estimate = (): CostEstimateView =>
    ({
      sections: [
        {
          id: "ai",
          rows: [
            {
              task: "decision",
              model: "m",
              reasoning: null,
              items: 5,
              cached: 0,
              estInputTokens: 1234,
              estOutputTokens: 56,
              lowMicroUsd: null,
              expectedMicroUsd: null,
              highMicroUsd: null,
              batchSavingsMicroUsd: null,
              executable: true,
              reason: "",
              calibrated: false,
              requests: 5,
            },
          ],
          totals: { lowMicroUsd: 0, expectedMicroUsd: 0, highMicroUsd: 0 },
        },
      ],
      totals: { lowMicroUsd: 0, expectedMicroUsd: 0, highMicroUsd: 0 },
      budget: { budgetMicroUsd: 5_000_000, consumedMicroUsd: 0, remainingMicroUsd: 5_000_000, warning: false, halted: false },
      thresholdMicroUsd: 1_000_000_000,
      confirmationRequired: true,
      priceUnknown: true,
    }) as unknown as CostEstimateView;

  it.each([
    ["de", "Preis unbekannt", "Das Budget begrenzt diese Aufgabe nicht", "+ unbekannt", /5 Requests/, /1\.234/],
    ["en", "Price unknown", "The budget does not limit this task", "+ unknown", /5 requests/, /1,234/],
  ])("nennt Requests, Tokens und den Hinweis (%s)", async (lang, price, budget, suffix, requests, tokens) => {
    await act(async () => {
      await setLanguage(lang);
    });
    render(<AiDialogHost />);
    let answer: Promise<boolean> | null = null;
    act(() => {
      answer = showCostEstimate(estimate());
    });
    const dialog = await screen.findByRole("dialog");
    const row = dialog.querySelector('tr[data-task="decision"]')?.textContent ?? "";
    expect(row.toLowerCase()).toContain(price.toLowerCase());
    expect(row).toMatch(requests);
    expect(row).toMatch(tokens);
    expect(row).not.toMatch(/0[.,]0000/);
    expect(dialog.textContent).toContain(budget);
    expect(dialog.querySelector("[data-ai-estimate-total]")?.textContent).toContain(suffix);
    fireEvent.click(within(dialog).getAllByRole("button", { name: /Abbrechen|Cancel/ })[0]);
    await expect(answer).resolves.toBe(false);
  });
});
