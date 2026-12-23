// Unabhängige Abnahme M4-F02: Schalter „KI (Vorschau)“ und KI-Oberfläche (Testagent; Grundlage allein Spec und Plan).
// acceptance: independent
//
// Quellen: docs/spec/05-ui.md UI-004 ([M4] Tabs AI, AI Decisions, AI Suggestions, AI Search), UI-013 (Statusleistenfeld
// `Kosten`, Feldname „Kosten:“ / „Cost:“; sichtbar nur mit Schalter an und aktiven KI-Aufgaben, M4.md 3.3 Nachtrag 7), UI-016 (Leerzustände, Codes und Vorrang), docs/spec/schemas/settings.schema.json
// (`ai_app.preview_enabled`, Standard aus), docs/plan/M4.md E1 (E-2 b) und 3.3 (Tabs, Feld Kosten, Einstellungsabschnitt
// „KI“ und Konfigurationsseiten nur mit eingeschaltetem Schalter). Läuft gegen den echten Kern (os-app-bridge,
// OS_E2E_TRANSPORT=bridge); jeder Test hat ein eigenes, leeres Home (freshState).
import type { Page, WebSocket } from "@playwright/test";
import { expect, test, type AppFixture } from "../fixtures/app";

test.use({ freshState: true });

// 05 UI-004: vier KI-Tabs; „AI“ ist mit INTEG-174 gebaut (in 1.1 drei, K4-106).
const AI_TABS = ["AI", "AI Decisions", "AI Suggestions", "AI Search"] as const;
// M4.md 3.3 Nachtrag (8, berichtigt): deutsche Anzeigenamen der KI-Tabs.
const AI_TABS_DE = ["KI", "KI-Entscheidungen", "KI-Vorschläge", "KI-Suche"] as const;
// UI-016: abschließende Codes. Ohne Crawl gilt NO_DATA_YET (Rang 8); NO_MATCH (9) und NOT_APPLICABLE (10) haben einen
// größeren Rang und dürfen dann nicht erscheinen, NO_SELECTION betrifft nur Detail-Tabs.
const ALLOWED_WITHOUT_CRAWL = new Set([
  "MODE_UNSUPPORTED", "NEEDS_JS_RENDERING", "FEATURE_DISABLED", "HTML_NOT_STORED", "RENDERED_HTML_NOT_STORED",
  "API_NOT_CONNECTED", "NEEDS_CRAWL_ANALYSIS", "NO_DATA_YET",
]);
// 05 UI-004, Nachtrag 01.12.2026 (K4-19): Beschriftung „KI“ / „AI“ ohne „(Vorschau)“ / „(preview)“.
const SWITCH = /^(KI|AI)$/;
const COST = /^(Kosten|Cost):/;

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

/**
 * Setzt für den Crawl des Fensters KI-Aufgaben aktiv (Aufrufweg laut Orchestrator: `config.get` lesen, `config.ai.enabled`
 * und `config.ai.suggestions.title` setzen, per `config.set` zurückschreiben). Ohne geöffneten Crawl wirkt das auf den
 * Konfigurationsentwurf des Fensters.
 */
async function activateAiTasks(page: Page) {
  await page.evaluate(async () => {
    const path = "/src/ipc/config.ts";
    const { config } = await import(/* @vite-ignore */ path);
    const dto = await config.get();
    const ai = (dto.config.ai ??= {}) as Record<string, unknown>;
    ai.enabled = true;
    ai.suggestions = { ...((ai.suggestions as Record<string, unknown> | undefined) ?? {}), title: true };
    await config.set(dto);
  });
}
/** UI-013 / M4.md 3.3 Nachtrag (7): Feld „Kosten“ nur mit Schalter an UND aktiven KI-Aufgaben. Kurz warten, dann zählen. */
async function expectNoCostField(page: Page, what: string) {
  await page.waitForTimeout(2_000);
  await expect.soft(page.getByText(COST), what).toHaveCount(0);
}

/** Zeichnet die über die Bridge gesendeten Commands auf (Websocket-Frames). */
function recordCommands(page: Page): string[] {
  const sent: string[] = [];
  page.on("websocket", (ws: WebSocket) => ws.on("framesent", (e) => sent.push(String(e.payload))));
  return sent;
}
const aiCommandsIn = (frames: string[]) => frames.filter((f) => /"ai\.[A-Za-z.]+"/.test(f));

async function openMain(page: Page, app: AppFixture) {
  await app.open(page, "main");
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  await language(page, "en");
}

async function openSettings(page: Page, app: AppFixture) {
  await app.open(page, "settings", { "": "" });
  await expect(page.getByRole("tab").first()).toBeVisible({ timeout: 20_000 });
}

/** Alle Top-Tabs über die Gruppen der Navigationsleiste (UI-004, K2-77): Name → Gruppe. */
async function topTabs(page: Page): Promise<Map<string, string>> {
  const found = new Map<string, string>();
  const groups = page.locator(".u34-nav [data-group]");
  const ids = await groups.evaluateAll((els) => els.map((e) => e.getAttribute("data-group") ?? ""));
  for (const id of ids) {
    if (id === "overview" || id === "config") continue;
    const button = page.locator(`.u34-nav [data-group="${id}"] .u34-nav-button`);
    if (await button.isDisabled()) continue;
    await button.click();
    for (const text of await page.locator(".u10-top-tabs [role=tab]").allInnerTexts()) found.set(text.split("\n")[0].trim(), id);
  }
  return found;
}

/** Einträge des Menüs „Konfiguration ▾“. */
async function configEntries(page: Page): Promise<string[]> {
  await page.locator('.u34-nav [data-group="config"] .u34-nav-button').click();
  const menu = page.getByRole("menu");
  await expect(menu).toBeVisible();
  const entries = (await menu.getByRole("menuitem").allInnerTexts()).map((s) => s.trim());
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  return entries;
}

/** Seiten in der Navigation des Konfigurationsdialogs (geöffnet über den ersten Eintrag von „Konfiguration ▾“). */
async function configDialogPages(page: Page): Promise<string[]> {
  await page.locator('.u34-nav [data-group="config"] .u34-nav-button').click();
  await page.getByRole("menu").getByRole("menuitem").first().click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible({ timeout: 10_000 });
  const pages = (await dialog.locator(".os-config-nav .os-config-item").allInnerTexts()).map((s) => s.trim());
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  return pages;
}

async function settingsTabs(page: Page): Promise<string[]> {
  return (await page.getByRole("tab").allInnerTexts()).map((s) => s.trim());
}

async function setSwitch(settings: Page, on: boolean) {
  await settings.getByRole("tab", { name: /^(General|Allgemein)$/ }).click();
  const sw = settings.getByRole("switch", { name: SWITCH });
  await expect(sw).toHaveCount(1);
  // K4-19: „KI“/„AI“ heißt auch der Einstellungsabschnitt; geklickt wird die Beschriftung im Panel „Allgemein“.
  if ((await sw.isChecked()) !== on) await settings.getByRole("tabpanel", { name: /^(General|Allgemein)$/ }).getByText(SWITCH).click();
  if (on) await expect(sw).toBeChecked();
  else await expect(sw).not.toBeChecked();
  // The switch flips optimistically before `settings.set` reaches the core; a reload must not overtake the write. Wait
  // until the core itself reports the new state (`settings.get`).
  await expect.poll(() => settings.evaluate(async () => {
    const path = "/src/ipc/settings.ts";
    const { settings: api } = await import(/* @vite-ignore */ path);
    return (await api.get()).aiApp?.previewEnabled === true;
  }), `core reports the switch ${on ? "on" : "off"}`).toBe(on);
}

// spec: UI-004 [M4]
// spec: UI-013 [M4]
// acceptance: independent
test("switch off (default): no AI tabs, no cost field, no AI configuration pages, no AI commands sent", async ({ page, app }) => {
  test.setTimeout(120_000);
  expect(app.mode, "Abnahme läuft gegen den echten Kern (OS_E2E_TRANSPORT=bridge)").toBe("bridge");
  const frames = recordCommands(page);
  await openMain(page, app);
  const tabs = await topTabs(page);
  expect(tabs.has("Internal"), `Top-Tabs: ${[...tabs.keys()]}`).toBe(true);
  for (const tab of AI_TABS) expect(tabs.has(tab), `${tab} bei Schalter aus: ${[...tabs.keys()]}`).toBe(false);
  // Auch die ▾-Listen der Gruppen (alle Tabs einer Gruppe, sichtbar und ausgeblendet) nennen keinen KI-Tab.
  for (const chevron of await page.locator(".u34-nav .u34-nav-chevron").all()) {
    await chevron.click();
    const items = (await page.getByRole("menu").getByRole("menuitem").allInnerTexts()).map((s) => s.trim());
    for (const tab of AI_TABS) expect(items, "Gruppenliste").not.toContain(tab);
    await page.keyboard.press("Escape");
  }
  const config = await configEntries(page);
  expect(config.filter((e) => /(^|: )(AI|KI)$/.test(e)), `Konfiguration ▾: ${config}`).toEqual([]);
  const dialog = await configDialogPages(page);
  expect(dialog.filter((e) => /^(AI|KI)$/.test(e)), `Konfigurationsdialog: ${dialog}`).toEqual([]);
  await expect(page.getByText(COST)).toHaveCount(0);
  await language(page, "de");
  await expect(page.getByText(COST)).toHaveCount(0);
  // Nachtrag (7): auch mit aktiven KI-Aufgaben kein Feld, solange der Schalter aus ist.
  await activateAiTasks(page);
  await expectNoCostField(page, "Schalter aus, KI-Aufgaben aktiv");
  expect(aiCommandsIn(frames), "KI-Commands bei Schalter aus").toEqual([]);
});

// spec: UI-004 [M4]
// acceptance: independent
// 05 UI-004, Nachtrag 01.12.2026 (K4-19; vorher „switch off (default): no AI section, „KI (Vorschau)“ off“): Bridge wie eine
// neue Installation (`aiDefault`) – der Schalter „KI“ ist auf der Seite Allgemein an, der Abschnitt „KI“ / „AI“ ist da.
test.describe("default of a new installation (K4-19)", () => {
  test.use({ aiDefault: true });
  test("switch on (default): settings have the AI section, the switch „KI“ is on on General", async ({ page, app }) => {
    test.setTimeout(60_000);
    expect(app.mode).toBe("bridge");
    await openSettings(page, app);
    await language(page, "de");
    expect(await settingsTabs(page), "Einstellungsabschnitte").toContain("KI");
    await page.getByRole("tab", { name: "Allgemein", exact: true }).click();
    const sw = page.getByRole("switch", { name: "KI", exact: true });
    await expect(sw).toHaveCount(1);
    await expect(sw).toBeChecked();
    await language(page, "en");
    expect(await settingsTabs(page), "Settings sections").toContain("AI");
    await expect(page.getByRole("switch", { name: "AI", exact: true })).toBeChecked();
  });
});

// spec: UI-004 [M4]
// spec: UI-013 [M4]
// spec: UI-016
// acceptance: independent
test("switch on: four AI tabs with an empty state, AI settings section, AI configuration page, cost field; off again removes them", async ({ page, context, app }) => {
  test.setTimeout(240_000);
  expect(app.mode).toBe("bridge");
  // Die Teilkriterien sind unabhängig: weiche Prüfungen (expect.soft), damit ein roter Teil die übrigen nicht verdeckt.
  await openMain(page, app);
  const menuOff = await configEntries(page);
  const dialogOff = await configDialogPages(page);
  const tabsOff = await topTabs(page);

  const settings = await context.newPage();
  await openSettings(settings, app);
  const sectionsOff = await settingsTabs(settings);
  await setSwitch(settings, true);
  // Persistiert (Neustart des Fensters)
  await settings.reload();
  await expect(settings.getByRole("tab").first()).toBeVisible({ timeout: 20_000 });
  await language(settings, "de");
  const sectionsOn = await settingsTabs(settings);
  expect.soft(sectionsOn, "Einstellungsabschnitt „KI“").toContain("KI");
  expect.soft(sectionsOn.length, "genau ein zusätzlicher Abschnitt").toBe(sectionsOff.length + 1);
  await language(settings, "en");
  expect.soft(await settingsTabs(settings), "Settings section „AI“ (Nachtrag 8)").toContain("AI");
  await language(settings, "de");
  if (sectionsOn.includes("KI")) {
    await settings.getByRole("tab", { name: "KI", exact: true }).click();
    // M4-U01: der Abschnitt KI hat eine eigene, benannte Reitergruppe („KI-Einstellungen“); gemeint ist das Panel des Abschnitts.
    await expect.soft(settings.getByRole("tabpanel", { name: "KI", exact: true })).toBeVisible();
  }

  await page.reload();
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  await language(page, "en");
  const tabsOn = await topTabs(page);
  for (const tab of AI_TABS) expect.soft(tabsOn.has(tab), `${tab} fehlt bei Schalter an: ${[...tabsOn.keys()]}`).toBe(true);
  // Alle übrigen Tabs bleiben erhalten.
  for (const tab of tabsOff.keys()) expect.soft(tabsOn.has(tab), tab).toBe(true);
  expect.soft(tabsOn.size).toBe(tabsOff.size + AI_TABS.length);

  // UI-016: jeder KI-Tab zeigt ohne Crawl einen Leerzustand mit genau einem Code aus der Liste.
  for (const tab of AI_TABS) {
    if (!tabsOn.has(tab)) continue;
    await page.locator(`.u34-nav [data-group="${tabsOn.get(tab)}"] .u34-nav-button`).click();
    await page.locator(".u10-top-tabs").getByRole("tab", { name: tab, exact: true }).click();
    await expect(page.locator(".u10-top-tabs").getByRole("tab", { name: tab, exact: true })).toHaveAttribute("aria-selected", "true");
    const empty = page.locator(".u10-grid-host [data-empty-state]");
    await expect.soft(empty, `${tab}: Leerzustand`).toHaveCount(1, { timeout: 15_000 });
    if ((await empty.count()) !== 1) continue;
    await expect.soft(empty).toBeVisible();
    const code = (await empty.getAttribute("data-empty-state")) ?? "";
    expect.soft(ALLOWED_WITHOUT_CRAWL.has(code.replace(/\(.*\)$/, "")), `${tab}: Code ${code}`).toBe(true);
  }

  // Konfigurationsseiten: im Dialog und im Einstieg „Konfiguration ▾“ kommen Einträge dazu, alle bisherigen bleiben.
  const dialogOn = await configDialogPages(page);
  for (const entry of dialogOff) expect.soft(dialogOn, entry).toContain(entry);
  expect.soft(dialogOn.length, `Konfigurationsdialog an: ${dialogOn}`).toBeGreaterThan(dialogOff.length);
  const menuOn = await configEntries(page);
  for (const entry of menuOff) expect.soft(menuOn, entry).toContain(entry);
  expect.soft(menuOn.length, `Konfiguration ▾ an: ${menuOn}`).toBeGreaterThan(menuOff.length);

  // Nachtrag (8, berichtigt 23.11.2026): die KI-Tabs werden übersetzt – Deutsch „KI“, „KI-Entscheidungen“, „KI-Vorschläge“,
  // „KI-Suche“; Englisch die vier englischen Namen (oben geprüft).
  await language(page, "de");
  const tabsDe = await topTabs(page);
  for (const tab of AI_TABS_DE) expect.soft(tabsDe.has(tab), `${tab} auf Deutsch: ${[...tabsDe.keys()]}`).toBe(true);
  for (const tab of AI_TABS) expect.soft(tabsDe.has(tab), `${tab} auf Deutsch nicht englisch`).toBe(false);
  await language(page, "en");

  // UI-013 / Nachtrag (7): Schalter an ohne aktive KI-Aufgaben → kein Feld; mit aktiven KI-Aufgaben → Feld, Feldname je Sprache.
  await expectNoCostField(page, "Schalter an, keine KI-Aufgaben");
  await activateAiTasks(page);
  await expect.soft(page.getByText(/^Cost:/)).toHaveCount(1, { timeout: 10_000 });
  await language(page, "de");
  await expect.soft(page.getByText(/^Kosten:/)).toHaveCount(1);
  await language(page, "en");

  // Ausschalten entfernt die KI-Oberfläche wieder.
  await setSwitch(settings, false);
  await settings.reload();
  await expect(settings.getByRole("tab").first()).toBeVisible({ timeout: 20_000 });
  await language(settings, "de");
  expect.soft(await settingsTabs(settings)).not.toContain("KI");
  expect.soft((await settingsTabs(settings)).length).toBe(sectionsOff.length);
  await page.reload();
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  await language(page, "en");
  const tabsAgain = await topTabs(page);
  for (const tab of AI_TABS) expect.soft(tabsAgain.has(tab), `${tab} nach dem Ausschalten`).toBe(false);
  expect.soft([...tabsAgain.keys()].sort()).toEqual([...tabsOff.keys()].sort());
  expect.soft(await configDialogPages(page)).toEqual(dialogOff);
  expect.soft(await configEntries(page)).toEqual(menuOff);
  await expect.soft(page.getByText(COST)).toHaveCount(0);
});

// spec: UI-004 [M4]
// spec: UI-013 [M4]
// acceptance: independent
test("toggling the switch in the settings window updates the open main window without reload", async ({ page, context, app }) => {
  test.setTimeout(120_000);
  expect(app.mode).toBe("bridge");
  await openMain(page, app);
  const settings = await context.newPage();
  await openSettings(settings, app);

  await setSwitch(settings, true);
  await expect.poll(async () => { const tabs = await topTabs(page); return AI_TABS.filter((t) => tabs.has(t)).length; }, { timeout: 15_000 }).toBe(AI_TABS.length);
  // Nachtrag (7): ohne aktive KI-Aufgaben kein Feld; nach dem Aktivieren erscheint es ohne Neuladen.
  await expectNoCostField(page, "Schalter an, keine KI-Aufgaben");
  await activateAiTasks(page);
  await expect(page.getByText(COST)).toHaveCount(1, { timeout: 10_000 });

  await setSwitch(settings, false);
  await expect.configure({ soft: true }).poll(async () => { const tabs = await topTabs(page); return AI_TABS.filter((t) => tabs.has(t)).length; }, { timeout: 15_000 }).toBe(0);
  await expect.soft(page.getByText(COST)).toHaveCount(0);
});

// spec: UI-004 [M4]
// acceptance: independent
// M4.md 3.3, Nachtrag 23.11.2026 (5)/(6): Das Umschalten wirkt in offenen Fenstern sofort – Einstellungsabschnitt „KI“ und
// KI-Konfigurationsseiten (Dialog und Menü „Konfiguration ▾“) kommen ohne Neuladen dazu und verschwinden wieder.
test("toggling the switch adds and removes the AI settings section and configuration pages without reload", async ({ page, context, app }) => {
  test.setTimeout(180_000);
  expect(app.mode).toBe("bridge");
  await openMain(page, app);
  const menuOff = await configEntries(page);
  const dialogOff = await configDialogPages(page);
  const settings = await context.newPage();
  await openSettings(settings, app);
  await language(settings, "de");
  const sectionsOff = await settingsTabs(settings);
  expect(sectionsOff).not.toContain("KI");

  await setSwitch(settings, true);
  // Nur über die Anzahl: ein Neuaufbau nach der Einstellungsänderung kann die zuvor im Fenster gesetzte Sprache zurücksetzen.
  await expect.configure({ soft: true }).poll(async () => (await settingsTabs(settings)).length, { timeout: 15_000, message: "genau ein zusätzlicher Abschnitt" }).toBe(sectionsOff.length + 1);
  await expect.configure({ soft: true }).poll(async () => (await configDialogPages(page)).length, { timeout: 15_000 }).toBeGreaterThan(dialogOff.length);
  await expect.configure({ soft: true }).poll(async () => (await configEntries(page)).length, { timeout: 15_000 }).toBeGreaterThan(menuOff.length);

  await setSwitch(settings, false);
  await expect.configure({ soft: true }).poll(async () => (await settingsTabs(settings)).length, { timeout: 15_000, message: "Abschnitt „KI“ wieder entfernt" }).toBe(sectionsOff.length);
  await expect.configure({ soft: true }).poll(() => configDialogPages(page), { timeout: 15_000 }).toEqual(dialogOff);
  await expect.configure({ soft: true }).poll(() => configEntries(page), { timeout: 15_000 }).toEqual(menuOff);
});
