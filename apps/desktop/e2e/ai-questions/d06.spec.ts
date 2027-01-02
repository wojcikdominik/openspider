// M4-D06 gegen die echte Bridge: Bibliotheksdialog und Fragen-Editor (08 AI-030, AI-031) auf der Konfigurationsseite „KI“,
// nur mit Schalter „KI (Vorschau)“ (05 UI-004, K4-89). Ohne Crawl arbeiten die Fragen-Commands auf dem Entwurf des Fensters.
// Kein KI-Request: die Fragen-Oberfläche sendet nichts. Fixtures: `tests/fixtures/ai/questions-ui/`. Gewartet wird nur auf
// Zustände und nach dem Schließen eines Dialogs auf das zugängliche Element.
import AxeBuilder from "@axe-core/playwright";
import { readFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { expect, test, type Alpha } from "../alpha/fixture";

const fixture = (name: string): string => readFileSync(new URL(`../../../../tests/fixtures/ai/questions-ui/${name}`, import.meta.url), "utf8");

async function axe(page: Page, scope: string) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => ({ rule: v.id, impact: v.impact, nodes: v.nodes.map((n) => n.target.join(" ")) })), scope).toEqual([]);
}

async function preview(alpha: Alpha, on: boolean) {
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: on } } });
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (lang) => {
    const prefsPath = "/src/state/prefs.ts";
    await (await import(/* @vite-ignore */ prefsPath)).usePrefs.getState().patch({ general: { language: lang } });
  }, lang);
}

async function openAiPage(page: Page) {
  await page.evaluate(async () => {
    const path = "/src/features/config/frame/store.ts";
    (await import(/* @vite-ignore */ path)).openConfig({ anchor: "ai.questions" });
  });
}

async function profileAi(alpha: Alpha): Promise<{ questions: { id: string; version: string }[]; active_questions: string[] }> {
  const dto = await alpha.invoke<{ config: { ai: { questions: { id: string; version: string }[]; active_questions: string[] } } }>("config.get");
  return dto.config.ai;
}

// spec: AI-031 [M4]
// spec: UI-004 [M4]
// Kriterien (3), (4) (Teil Profil), (7), (8): Reiter, schreibgeschützte Systemfrage, Aktivieren schreibt nur die `id`, Schließen
// direkt nach dem Klick verliert nichts (UI-125); Segment-Hinweis de/en; axe in Dialog und Editor (de, en); Schalter aus → nichts.
test("Bibliotheksdialog: Aktivieren, Bearbeiten als Kopie, Segment-Hinweis; axe de/en; ohne Schalter keine Oberfläche", async ({ alpha }) => {
  // Obergrenze für die vielen Schritte (kein Zeitbudget; gewartet wird auf Zustände).
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await preview(alpha, true);
  await language(page, "en");
  await alpha.invoke("ai.questionsImport", { text: fixture("blog-tone.question.json") });
  await openAiPage(page);
  const open = page.getByRole("button", { name: "Open question library …" });
  await expect(open).toBeVisible();
  await open.click();
  const library = page.getByRole("dialog", { name: "Question library" });
  await expect(library).toBeVisible();
  await expect(library.getByRole("tab", { name: "System" })).toBeVisible();
  const pageType = library.locator('tr[data-question-id="page-type"]');
  await expect(pageType).toContainText("read-only");
  await axe(page, "[data-ai-question-library]");

  // Aktivieren und sofort schließen: die bestätigte Bedienung geht nicht verloren; nur die `id` landet im Profil.
  const before = await profileAi(alpha);
  // Klick auf das sichtbare Kästchen (die Beschriftung ist nur für Screenreader sichtbar).
  await pageType.locator(".os-checkbox").click();
  await library.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("button", { name: "Open question library …" })).toBeVisible();
  await expect(page.getByRole("dialog", { name: "Question library" })).toHaveCount(0);
  await expect.poll(async () => (await profileAi(alpha)).active_questions).toEqual(["page-type"]);
  expect((await profileAi(alpha)).questions).toEqual(before.questions);

  // „Bearbeiten“ der Systemfrage → Benutzerkopie im Editor; Segment-Hinweis in Zeile und am Geltungsbereich.
  await page.getByRole("button", { name: "Open question library …" }).click();
  await expect(library).toBeVisible();
  await library.locator('tr[data-question-id="soft-404"]').getByRole("button", { name: "Edit" }).click();
  const editor = page.getByRole("dialog", { name: /^Edit question: / });
  await expect(editor).toBeVisible();
  await editor.getByRole("tab", { name: "JSON" }).click();
  await expect(editor.getByRole("textbox", { name: "Question file (JSON)" })).toHaveValue(/"soft-404-custom"/);
  await expect(editor.getByText(/^Valid\. Version after saving: /)).toBeVisible();
  await axe(page, "[data-ai-question-editor]");
  await editor.getByRole("button", { name: "Cancel" }).click();
  await expect(library).toBeVisible();
  await library.getByRole("tab", { name: "User" }).click();
  await expect(library.locator('tr[data-question-id="soft-404-custom"]')).toContainText("(custom)");
  await expect(library.locator('tr[data-question-id="blog-tone"] [data-ai-segment-hint]')).toHaveText("Segment: Blog – Questions limited to a segment run after the crawl (Start AI analysis).");

  await language(page, "de");
  const bibliothek = page.getByRole("dialog", { name: "Fragenbibliothek" });
  await expect(bibliothek).toBeVisible();
  await bibliothek.getByRole("tab", { name: "Benutzer" }).click();
  await expect(bibliothek.locator('tr[data-question-id="blog-tone"] [data-ai-segment-hint]')).toHaveText("Segment „Blog“ – Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten).");
  await axe(page, "[data-ai-question-library]");
  await bibliothek.locator('tr[data-question-id="blog-tone"]').getByRole("button", { name: "Bearbeiten" }).click();
  const editorDe = page.getByRole("dialog", { name: "Frage bearbeiten: Blog Tone" });
  await expect(editorDe.locator("[data-ai-question-scope] [data-ai-segment-hint]")).toHaveText("Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten).");
  await axe(page, "[data-ai-question-editor]");
  await editorDe.getByRole("button", { name: "Abbrechen" }).click();
  await expect(bibliothek).toBeVisible();
  await bibliothek.getByRole("button", { name: "Schließen" }).click();
  await expect(page.getByRole("button", { name: "Fragenbibliothek öffnen …" })).toBeVisible();
  await page.keyboard.press("Escape");
  await language(page, "en");

  // Schalter aus → keine Fragen-Oberfläche; die Commands antworten wie die übrigen KI-Commands.
  await preview(alpha, false);
  await openAiPage(page);
  await expect(page.getByRole("dialog").first()).toBeVisible();
  await expect(page.getByRole("button", { name: "Open question library …" })).toHaveCount(0);
  await expect(page.locator("[data-ai-questions-section]")).toHaveCount(0);
  const refused = await page.evaluate(async () => {
    const path = "/src/ipc/client.ts";
    const { client } = await import(/* @vite-ignore */ path);
    try {
      await client.invoke("ai.questionsList");
      return "";
    } catch (e) {
      return String((e as { cmdError?: { messageKey?: string } }).cmdError?.messageKey ?? e);
    }
  });
  expect(refused).toBe("err-ai-preview-off");
});

// spec: AI-030 [M4]
// spec: AI-031 [M4]
// Kriterien (1), (2), (6): Editor zeigt Fehler mit Feldangabe und speichert nichts; Export → Import identisch, Import mit anderer
// Definition fragt „Ersetzen / Als Kopie speichern“; Import einer Bildfrage → übernommen und wählbar, ungültig → Feldfehler.
test("Fragen-Editor und Import: Feldfehler, Konflikt mit Kopie, Bildfrage importiert", async ({ alpha }) => {
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await preview(alpha, true);
  await language(page, "en");
  await openAiPage(page);
  await page.getByRole("button", { name: "Open question library …" }).click();
  const library = page.getByRole("dialog", { name: "Question library" });
  await expect(library).toBeVisible();

  // (1) Ungültige Frage: Großbuchstabe in `id`.
  await library.getByRole("button", { name: "New question …" }).click();
  const editor = page.getByRole("dialog", { name: "New question" });
  await editor.getByRole("tab", { name: "JSON" }).click();
  await editor.getByRole("textbox", { name: "Question file (JSON)" }).fill(fixture("invalid-uppercase-id.question.json"));
  await expect(editor.locator('[data-field="/id"]')).toBeVisible();
  await editor.getByRole("button", { name: "Save" }).click();
  await expect(editor.locator('[data-field="/id"]')).toBeVisible();
  expect((await profileAi(alpha)).questions).toEqual([]);
  // Gültige Frage speichern.
  await editor.getByRole("textbox", { name: "Question file (JSON)" }).fill(fixture("product-page.question.json"));
  await expect(editor.getByText("Valid. Version after saving: 1.2.0")).toBeVisible();
  await editor.getByRole("button", { name: "Save" }).click();
  await expect(library.getByText("Question saved: product-page (1.2.0)")).toBeVisible();
  await expect(library.locator('tr[data-question-id="product-page"]')).toBeVisible();

  // (2) Import mit anderer Definition → Rückfrage, „Als Kopie speichern“ legt `-copy` an.
  await library.getByRole("button", { name: "Import …" }).click();
  let dialog = page.getByRole("dialog", { name: "Import question" });
  await dialog.getByRole("textbox", { name: "Content of the question file (JSON)" }).fill(fixture("product-page-changed.question.json"));
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  const conflict = page.getByRole("dialog", { name: "Question already exists" });
  await expect(conflict.getByRole("button", { name: "Replace" })).toBeVisible();
  await axe(page, "[data-ai-import-conflict]");
  await conflict.getByRole("button", { name: "Save as copy" }).click();
  await expect(library.getByText("Saved as copy: product-page-copy")).toBeVisible();
  expect((await profileAi(alpha)).questions.map((q) => q.id)).toEqual(["product-page", "product-page-copy"]);

  // Export → Import derselben Datei: identisch, nichts geändert.
  const exported = await alpha.invoke<{ text: string }>("ai.questionsExport", { id: "product-page" });
  await library.getByRole("button", { name: "Import …" }).click();
  dialog = page.getByRole("dialog", { name: "Import question" });
  await dialog.getByRole("textbox", { name: "Content of the question file (JSON)" }).fill(exported.text);
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  await expect(library.getByText("The question product-page already exists with an identical definition.")).toBeVisible();

  // (6) Bildfrage: ungültig (ohne Feld `image`) → Fehler mit Feldangabe, nichts gespeichert; gültig → importiert und wählbar.
  // Umgeschrieben auf 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
  const stored = await profileAi(alpha);
  await library.getByRole("button", { name: "Import …" }).click();
  dialog = page.getByRole("dialog", { name: "Import question" });
  const content = dialog.getByRole("textbox", { name: "Content of the question file (JSON)" });
  await content.fill(JSON.stringify({ ...(JSON.parse(fixture("image-alt.question.json")) as object), inputs: ["alt"] }));
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  await expect(dialog.locator('[data-field^="/inputs"]').first()).toBeVisible();
  await axe(page, "[data-ai-import]");
  expect(await profileAi(alpha)).toEqual(stored);
  await content.fill(fixture("image-alt.question.json"));
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  const imageRow = library.locator('tr[data-question-id="image-alt"]');
  await expect(imageRow).toHaveAttribute("data-state", "ok");
  await expect(imageRow.getByRole("checkbox", { name: "Alt Text Matches active" })).toBeEnabled();
  await expect(library).toBeVisible();
});
