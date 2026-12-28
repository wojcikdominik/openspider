import { expect, it } from "vitest";
import { i18n } from "../i18n";
import { canonKey, filterLabel } from "../i18n/canon";
import { groupTabs } from "./tabs";
import { pages } from "../features/config/pages/spider";
import { isLiveField } from "../features/config/frame/model";

// spec: TECH-320
it("Social steht in der Gruppe „Inhalte“ direkt nach Structured Data", () => {
  expect(groupTabs(["Images", "Structured Data", "Social", "Sitemaps"], "content")).toEqual(["Images", "Structured Data", "Social"]);
});

// spec: TECH-320, TECH-323
it("die Optionen stehen unter Spider › Extraktion, die Grenzwerte in den Voreinstellungen und wirken ohne Neu-Crawl", () => {
  const paths = (id: string) => pages.find(p => p.id === id)!.fields.map(f => f.path);
  expect(paths("spider-extraction")).toEqual(expect.arrayContaining(["extraction.social", "extraction.social_images"]));
  const limits = ["social.image_min_px", "social.image_recommended_width", "social.image_recommended_height", "social.image_max_bytes"];
  expect(paths("spider-presets").filter(p => p.startsWith("social."))).toEqual(limits);
  for (const key of limits) expect(isLiveField(key), key).toBe(true);
});

// spec: TECH-320, TECH-321, TECH-322, TECH-323
it("Tab, Filter und Spalten haben Bezeichnungen in Deutsch und Englisch", async () => {
  const registry = (await import("../../../../crates/os-analyze/src/tabs/social.rs?raw")).default;
  const names = (kind: RegExp) => [...registry.matchAll(kind)].map(m => m[1]);
  const filters = names(/^ +(?:image_)?filter\("([^"]+)"/gm);
  const columns = names(/^ +(?:image_)?column\("([^"]+)"/gm);
  expect(filters).toHaveLength(12);
  expect(columns).toHaveLength(23);
  for (const lang of ["de", "en"]) {
    const messages = (await import(`../i18n/canon/i18n/${lang}.ftl?raw`)).default as string;
    const keys = new Set(messages.split("\n").map(line => line.split(" = ")[0]));
    const wanted = [canonKey("tab", "Social"), ...filters.map(f => canonKey("filter", f)), ...columns.map(c => canonKey("column", c))];
    expect(wanted.filter(key => !keys.has(key)), lang).toEqual([]);
  }
  for (const lang of ["de", "en"]) expect(i18n.translate(lang, canonKey("tab", "Social")), lang).toBe("Social");
  const over = { id: "Social Image Over 5 MB", labelTemplate: "Social Image Over {social.image_max_bytes} MB" };
  const label = (lang: string) => filterLabel((key, args, options) => i18n.translate(lang, key, args, options), over).replace(/[\u2066-\u2069]/g, "");
  expect(label("de")).toBe("Vorschaubild über 5 MB");
  expect(label("en")).toBe("Social Image Over 5 MB");
});
