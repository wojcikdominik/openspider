// Unabhängige Abnahme zu „Eigene Header an Lighthouse senden“ (INTEG-132, Nachtrag 28.12.2026, Regeln 1 und 2):
// Schalter bei Quelle Lokal, ohne Angabe aus, Warnhinweis im Wortlaut der Spec daneben.
// acceptance: independent
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLanguage } from "../../i18n";
import type { JsonValue } from "../../ipc/gen/serde_json/JsonValue";
import { SourcePanel } from "./SourcePanel";
import type { ApiSources } from "./useApiSources";

const LABEL = "Eigene Header an Lighthouse senden";
const WARNING =
  "Lighthouse schickt diese Header an alle Hosts, von denen die Seite etwas lädt, auch an fremde. Nicht mit Zugangsdaten nutzen, wenn die Seite fremde Inhalte einbindet.";

const conn: ApiSources = {
  sources: null,
  error: null,
  stateOf: () => "disconnected",
  errorOf: () => null,
  reload: () => Promise.resolve(),
  connect: () => Promise.resolve(),
  disconnect: () => Promise.resolve(),
  removeAccount: () => Promise.resolve(),
};

function show(extra: Record<string, JsonValue>) {
  const onChange = vi.fn<(path: readonly string[], value: JsonValue) => void>();
  const values: Record<string, JsonValue> = { enabled: true, device: "mobile", lighthouse_path: null, metric_groups: [], limits: { retries: 5, concurrency: 5, window_s: 60 }, ...extra };
  render(
    <SourcePanel
      kind="psi"
      info={{ kind: "psi", labelKey: "api-psi", auth: "apiKey", connected: false, autoConnect: false, state: "disconnected", accounts: [] }}
      conn={conn}
      values={values}
      onChange={onChange}
    />,
  );
  return onChange;
}

beforeEach(async () => {
  await setLanguage("de");
});
afterEach(() => {
  cleanup();
});

describe("PageSpeed, Quelle Lokal: eigene Header", () => {
  // spec: INTEG-132
  it("ohne Angabe aus, mit Warnhinweis; Einschalten ändert nur diese Einstellung", () => {
    const onChange = show({ local: true });
    const toggle = screen.getByRole("switch", { name: LABEL });
    expect(toggle).not.toBeChecked();
    expect(screen.getByText(WARNING)).toBeVisible();
    fireEvent.click(toggle);
    expect(onChange.mock.calls).toEqual([[["send_headers"], true]]);
  });

  // spec: INTEG-132
  it("zeigt den gespeicherten Stand", () => {
    show({ local: true, send_headers: true });
    expect(screen.getByRole("switch", { name: LABEL })).toBeChecked();
    expect(screen.getByText(WARNING)).toBeVisible();
  });
});
