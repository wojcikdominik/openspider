// Unabhängige Abnahme M4-N01 (Oberfläche): Anzeigename des Exports `AI:Request Log` (08 AI-014, Nachtrag 28.11.2026,
// „Anzeigename des Exports“). Erwartungen allein aus der Spec; der kanonische Name kommt aus dem Exportkatalog des Kerns.
// acceptance: independent
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { i18n } from "../../i18n/index";

const CANONICAL = "AI:Request Log";

describe("AI:Request Log in der Oberfläche", () => {
  // spec: AI-014 [M4]
  it("der Kernkatalog führt genau den kanonischen Namen `AI:Request Log`", () => {
    // Fixture: der Exportkatalog des Kerns (`crates/os-export/src/catalog`).
    const source = readFileSync("../../crates/os-export/src/catalog/bulk_ai_request_log.rs", "utf8");
    expect(source).toContain(`"${CANONICAL}"`);
  });

  // spec: AI-014 [M4]
  it("heißt deutsch „Anfrageprotokoll“ im Bereich KI und englisch „Request Log“", () => {
    expect(i18n.has("de", CANONICAL)).toBe(true);
    expect(i18n.has("en", CANONICAL)).toBe(true);
    const de = i18n.translate("de", CANONICAL);
    const en = i18n.translate("en", CANONICAL);
    expect(de.endsWith("Anfrageprotokoll")).toBe(true);
    expect(de).not.toContain("Request Log");
    expect(en.endsWith("Request Log")).toBe(true);
    // Bereich KI: derselbe Bereichsname wie der Bereich `AI` selbst.
    const area = i18n.translate("de", "AI");
    expect(de.startsWith(area)).toBe(true);
    expect(de).not.toBe(CANONICAL);
  });
});
