import { afterEach, describe, expect, it } from "vitest";
import { canonKey, columnLabel, filterLabel, tabLabel, thresholdOf } from "./canon";
import { getT, i18n, setLanguage } from "./index";

afterEach(async () => { await setLanguage("en"); });

describe("canonical names in the UI language (A02-04)", () => {
  // spec: UI-121
  it("derives Fluent identifiers from canonical names without dots, braces or brackets", () => {
    expect(canonKey("filter", "Client Error (4xx)")).toBe("filter-client-error-4xx");
    expect(canonKey("filter", "Over {title.max_chars} Characters")).toBe("filter-over-title-max-chars-characters");
    expect(canonKey("tab", "Response Codes")).toBe("tab-response-codes");
    expect(canonKey("column", "H1-1 Length")).toBe("column-h1-1-length");
  });

  // spec: UI-121
  it("takes the threshold the core resolved from the filter id", () => {
    expect(thresholdOf("Over {title.max_chars} Characters", "Over 60 Characters")).toBe("60");
    expect(thresholdOf("HTML Document Over {validation.html_doc_max_bytes}MB", "HTML Document Over 2MB")).toBe("2");
    expect(thresholdOf("Missing", "Missing")).toBeUndefined();
  });

  // spec: UI-121
  it("shows tabs, filters and columns in German and keeps the canonical name in English", async () => {
    await setLanguage("de");
    const t = getT();
    expect(tabLabel(t, "Response Codes")).toBe("Antwortcodes");
    expect(tabLabel(t, "Internal")).toBe("Intern");
    expect(filterLabel(t, { id: "All", labelTemplate: "All" })).toBe("Alle");
    expect(filterLabel(t, { id: "Over 60 Characters", labelTemplate: "Over {title.max_chars} Characters" })).toBe("Über 60 Zeichen");
    expect(columnLabel(t, "Address")).toBe("Adresse");
    // Unknown names (e.g. from a newer core) fall back to the canonical name, never to a key.
    expect(columnLabel(t, "Brand New Column")).toBe("Brand New Column");
    await setLanguage("en");
    expect(tabLabel(getT(), "Response Codes")).toBe("Response Codes");
    expect(filterLabel(getT(), { id: "Over 60 Characters", labelTemplate: "Over {title.max_chars} Characters" })).toBe("Over 60 Characters");
  });

  // spec: UI-121
  // spec: TECH-300
  it("names every comparison column uniquely in both languages, the percent column with „%“", async () => {
    const numbers = ["Word Count", "Crawl Depth", "Inlinks", "Unique Inlinks", "Outlinks", "Unique Outlinks", "External Outlinks", "Unique External Outlinks", "Unique Types"];
    const texts = ["Indexability", "Indexability Status", "Title 1", "Meta Description 1", "H1-1", "Unique Type Names", "Canonical", "Redirect Target"];
    const keys = [...[...numbers, ...texts].flatMap(name => [`${name} (Current)`, `${name} (Previous)`]), ...numbers.flatMap(name => [`${name} Change`, `${name} Change %`]), "Content Change %"];
    await setLanguage("en");
    for (const key of keys) expect(columnLabel(getT(), key)).toBe(key);
    await setLanguage("de");
    const labels = keys.map(key => columnLabel(getT(), key));
    expect(new Set(labels).size).toBe(keys.length);
    expect(labels.filter(label => /Current|Previous|Change|Count|links$|Target|Names|Title|Depth/.test(label) && !/Links/.test(label))).toEqual([]);
    keys.forEach((key, i) => expect(labels[i]!.includes("%"), key).toBe(key.includes("%")));
    expect(["Word Count (Current)", "Word Count (Previous)", "Word Count Change", "Word Count Change %", "Inlinks Change %"].map(key => columnLabel(getT(), key)))
      .toEqual(["Wortanzahl (aktuell)", "Wortanzahl (vorher)", "Änderung Wortanzahl", "Änderung Wortanzahl in %", "Änderung Eingehende Links in %"]);
    expect(["Link Change", "Previous Anchor"].map(key => columnLabel(getT(), key))).toEqual(["Linkänderung", "Vorheriger Anker"]);
    // A newer element without its own name keeps the core's name, never a key.
    expect(columnLabel(getT(), "Brand New (Current)")).toBe("Brand New (aktuell)");
  });

  // spec: AI-020 (addendum 23.12.2026): own prompts read stored HTML only, so the hint names the setting.
  it("tells which setting an own prompt without stored HTML needs", () => {
    expect(i18n.translate("de", "status-hint-stored-html-missing")).toBe("Für diesen Prompt fehlt gespeichertes HTML – Seiten erneut crawlen, dabei muss „HTML speichern“ an sein (bei JavaScript-Rendering „Gerendertes HTML speichern“)");
    expect(i18n.translate("en", "status-hint-stored-html-missing")).toBe("Stored HTML is missing for this prompt – crawl the pages again with “Store HTML” turned on (with JavaScript rendering: “Store rendered HTML”)");
  });

  // spec: UI-121
  it("translates every canonical key of the catalog into German", () => {
    const keys = ["tab-", "filter-", "column-"];
    const de = (i18n as unknown as { has(lang: string, key: string): boolean });
    for (const key of ["tab-structured-data", "tab-custom-search", "filter-non-indexable", "column-indexability-status"]) {
      expect(keys.some(k => key.startsWith(k))).toBe(true);
      expect(de.has("de", key)).toBe(true);
    }
  });
});
