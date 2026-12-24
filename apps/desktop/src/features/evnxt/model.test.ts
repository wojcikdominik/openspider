import { describe, expect, it } from "vitest";
import { i18n, makeFormatters, makeT } from "../../i18n";
import type { CrawlListing } from "../../ipc/gen/CrawlListing";
import type { EvnxtConfirmation } from "../../ipc/gen/EvnxtConfirmation";
import { CONSENT, evnxtError, PREVIEW, send, site, upload } from "./fixtures/core";
import {
  byUrgency, codeText, crawlBlocker, ERROR_CODES, errorDetail, errorText, FAIL_REASONS, findingText, initialWebsite, NOT_SENDABLE, percent, PHASES, quotaText,
  selectionReason, sendBlockers, standingText, uploadReason, websiteLabel,
} from "./model";

const LANGS = ["de", "en"] as const;
const tools = (lang: string) => [makeT(lang), makeFormatters(lang)] as const;
const none = new Set<EvnxtConfirmation>();

describe.each(LANGS)("Texte zu Fehlern (%s)", (lang) => {
  const [t, f] = tools(lang);
  // spec: CLOUD-012
  // spec: UI-121
  it.each(ERROR_CODES)("%s hat einen eigenen Text, der keinen Code zeigt", (code) => {
    const text = codeText(t, f, code);
    expect(text).not.toBe(t("err-evnxt-unknown"));
    expect(text).not.toContain(code.includes("_") ? code : "err-evnxt");
    expect(text).not.toMatch(/\{|\$|undefined|null/);
    expect(errorText(t, f, evnxtError(code))).toBe(text);
  });

  it("zwei verschiedene Codes haben nicht denselben Text, außer sie meinen dasselbe", () => {
    const texts = ERROR_CODES.map((c) => codeText(t, f, c));
    expect(new Set(texts).size).toBe(ERROR_CODES.length);
  });

  // spec: CLOUD-018
  it.each(NOT_SENDABLE)("Grund %s ersetzt den allgemeinen Text zu source_not_stored und crawl_not_finished", (reason) => {
    expect(i18n.has(lang, `evnxt-not-${reason}`)).toBe(true);
    expect(errorText(t, f, evnxtError("source_not_stored", { reason }))).toBe(t(`evnxt-not-${reason}`));
    expect(errorText(t, f, evnxtError("crawl_not_finished", { reason }))).toBe(t(`evnxt-not-${reason}`));
  });

  // spec: CLOUD-013
  it.each(FAIL_REASONS)("gescheiterte Auswertung %s: eigener Text, die Meldung des Dienstes bleibt weg", (reason) => {
    const text = uploadReason(t, f, upload({ standing: "failed", reason, message: "raw service text" }));
    expect(text).not.toContain("raw service text");
    expect(text).not.toContain(reason);
    expect(text.length).toBeGreaterThan(20);
  });

  // spec: CLOUD-013
  it("Meldung des Dienstes nur bei rejected und unbekanntem Grund", () => {
    const message = "Something specific.";
    expect(errorText(t, f, evnxtError("rejected", { serviceCode: "teapot", message }))).toContain(message);
    expect(errorText(t, f, evnxtError("processing_failed", { reason: "new_reason", message }))).toContain(message);
    expect(uploadReason(t, f, upload({ standing: "failed", reason: "new_reason", message }))).toContain(message);
    for (const code of ERROR_CODES.filter((c) => c !== "rejected")) expect(errorText(t, f, evnxtError(code, { message, status: 400 })), code).not.toContain(message);
    expect(errorDetail(evnxtError("validation_failed", { message }))).toBe(message);
    expect(errorDetail(evnxtError("unauthenticated", { message }))).toBe("");
  });

  it("Angaben erscheinen lesbar: Größen, Datum, Sekunden, Namen", () => {
    expect(errorText(t, f, evnxtError("timeout", { seconds: 30 }))).toMatch(lang === "de" ? /^Zeitüberschreitung nach 30 s/ : /^Timed out after 30 s/);
    expect(errorText(t, f, evnxtError("disk_full", { needed: 5_000_000_000, free: 1_000_000 }))).toContain(f.bytes(5_000_000_000));
    expect(errorText(t, f, evnxtError("too_large", { size: 3_000_000_000, limit: 2_000_000_000 }))).toContain(f.bytes(2_000_000_000));
    expect(errorText(t, f, evnxtError("quota_exhausted", { renewsAt: "2027-01-01T12:00:00Z" }))).toContain(f.date("2027-01-01T12:00:00Z"));
    expect(errorText(t, f, evnxtError("quota_exhausted", { renewsAt: null }))).toBe(t("err-evnxt-quota-exhausted"));
    expect(errorText(t, f, evnxtError("secret_unreadable", { integration: "Majestic" }))).toContain("Majestic");
    expect(errorText(t, f, evnxtError("synced_folder", { service: "Dropbox" }))).toContain("Dropbox");
  });

  it("Fehler ohne Code und unbekannte Codes zeigen nie einen Schlüssel", () => {
    expect(errorText(t, f, { code: "InvalidInput", messageKey: "err-evnxt-key-required", args: {}, retryable: false })).toBe(t("err-evnxt-key-required"));
    expect(errorText(t, f, { code: "InvalidInput", messageKey: "err-evnxt-cloud-crawl-mode", args: {}, retryable: false })).toBe(t("err-evnxt-cloud-crawl-mode"));
    expect(errorText(t, f, { code: "Cancelled", messageKey: "err-cancelled", args: {}, retryable: false })).toBe(t("evnxt-cancelled"));
    expect(errorText(t, f, { code: "Internal", messageKey: "err-internal", args: {}, retryable: false })).toBe(t("err-evnxt-unknown"));
    expect(codeText(t, f, "brand_new_code")).toBe(t("err-evnxt-unknown"));
  });

  // spec: CLOUD-011
  it("ein Fund nennt Herkunft, Stelle und Anzahl", () => {
    const text = findingText(t, f, { kind: "secret", label: "Majestic", table: "page_html", column: "html", count: 1200 });
    for (const part of ["Majestic", "page_html.html", f.integer(1200)]) expect(text).toContain(part);
    for (const kind of ["userinfo", "secret", "siteCookie"] as const) expect(findingText(t, f, { kind, label: null, table: "urls", column: "url", count: 2 })).toContain("urls.url");
  });

  // spec: CLOUD-011
  it("ein Fund in einer Adresse nennt die Seite, die dorthin weiterleitet", () => {
    const finding = { kind: "userinfo", label: "https://site.test/alt", table: "urls", column: "url", count: 1 } as const;
    expect(findingText(t, f, finding)).toContain("https://site.test/alt");
    expect(findingText(t, f, finding)).not.toBe(findingText(t, f, { ...finding, label: null }));
  });

  it("Schritte, Haltegründe, Stände, Datenarten und Bestätigungen sind übersetzt", () => {
    const keys = [
      ...PHASES.map((p) => `evnxt-phase-${p}`),
      ...["connection", "throttled", "serviceError", "serviceOff", "keyInvalid", "scopeMissing"].map((r) => `evnxt-halt-${r}`),
      ...["pending", "transferring", "halted", "transferred", "processing", "ready", "failed", "aborted", "expired", "gone"].map((s) => `evnxt-standing-${s}`),
      ...CONSENT.dataKinds.map((k) => `evnxt-kind-${k}`),
      ...["login", "privateAddress", "siteCookies", "ownHeaders"].map((c) => `evnxt-confirm-${c}`),
    ];
    expect(keys.filter((k) => !i18n.has(lang, k))).toEqual([]);
  });
});

// spec: CLOUD-013
it("„received“ heißt überall „Übertragen, wartet auf Auswertung“", () => {
  expect(standingText(makeT("de"), { standing: "transferred" })).toBe("Übertragen, wartet auf Auswertung");
  expect(standingText(makeT("en"), { standing: "transferred" })).toBe("Uploaded, waiting for processing");
});

// spec: CLOUD-003
it("Kontingent: Werte des Dienstes, keine Angabe statt 0, Erneuerung nur, wenn gemeldet, unbekannte Einheit unverändert", () => {
  const [t, f] = tools("de");
  expect(quotaText(t, f, site("1", "a.test").quota)).toBe(`Kontingent: 3 von 100 verbraucht (Uploads pro Monat). Erneuert sich am ${f.date("2027-01-01T00:00:00Z")}.`);
  expect(quotaText(t, f, { used: 1, limit: 10, unit: "uploads_per_month" })).toBe("Kontingent: 1 von 10 verbraucht (Uploads pro Monat).");
  expect(quotaText(t, f, null)).toBe("Kontingent: keine Angabe");
  expect(quotaText(t, f, {})).toBe("Kontingent: keine Angabe");
  expect(quotaText(t, f, { used: 0, limit: 5, unit: "crawls_per_week" })).toContain("(crawls_per_week)");
  expect(quotaText(t, f, { used: 2, limit: 5 })).not.toContain("()");
});

it("ohne Namen steht die Domain einmal da", () => {
  expect(websiteLabel({ name: "", domain: "a.test" })).toBe("a.test");
  expect(websiteLabel({ name: "Laden", domain: "a.test" })).toBe("Laden (a.test)");
});

describe("Was vor dem Senden fehlt", () => {
  // spec: CLOUD-010
  it("nichts, wenn alles geklärt ist; sonst genau die offenen Punkte", () => {
    expect(sendBlockers(PREVIEW, "35", none)).toEqual([]);
    expect(sendBlockers(PREVIEW, null, none)).toEqual(["chooseWebsite"]);
    expect(sendBlockers({ ...PREVIEW, websites: [], preselected: null }, null, none)).toEqual(["noWebsite"]);
    expect(sendBlockers({ ...PREVIEW, notSendable: "sourceNotStored" }, null, none)).toEqual(["notSendable"]);
    expect(sendBlockers({ ...PREVIEW, accountError: evnxtError("timeout") }, null, none)).toEqual(["noAccount"]);
    expect(sendBlockers({ ...PREVIEW, account: { ...PREVIEW.account!, canSend: false } }, "35", none)).toEqual(["cannotSend"]);
    expect(sendBlockers({ ...PREVIEW, consentGranted: false }, "35", none)).toEqual(["consent"]);
    expect(sendBlockers({ ...PREVIEW, websites: [{ website: site("35", "example.org"), quotaBlocked: true }] }, "35", none)).toEqual(["quota"]);
    const locked = { ...PREVIEW, websites: [{ website: site("35", "example.org", { uploadsAllowed: false }), quotaBlocked: false }] };
    expect(sendBlockers(locked, initialWebsite(locked, undefined), none)).toEqual(["websiteLocked"]);
  });

  // spec: CLOUD-010
  it("jede verlangte Bestätigung einzeln", () => {
    const preview = { ...PREVIEW, confirmations: ["login", "privateAddress"] as EvnxtConfirmation[] };
    expect(sendBlockers(preview, "35", new Set(["login"] as const))).toEqual(["confirm"]);
    expect(sendBlockers(preview, "35", new Set(["login", "privateAddress"] as const))).toEqual([]);
  });

  it("Vorauswahl: gewünschte vor vorgeschlagener Website, nie eine gesperrte", () => {
    expect(initialWebsite(PREVIEW, "36")).toBe("36");
    expect(initialWebsite(PREVIEW, "99")).toBe("35");
    const locked = { ...PREVIEW, websites: [{ website: site("35", "example.org", { uploadsAllowed: false }), quotaBlocked: false }, { website: site("36", "b.test"), quotaBlocked: false }] };
    expect(initialWebsite(locked, "35")).toBe("36");
  });
});

// spec: CLOUD-010
it("nur abgeschlossene Spider-Crawls sind sendbar, sonst mit Grund", () => {
  const row = (phase: string, mode = "spider") => ({ crawl: { phase, mode } }) as unknown as CrawlListing;
  expect(crawlBlocker(null)).toBe("noCrawl");
  expect(selectionReason([row("completed")], true)).toBeNull();
  for (const phase of ["running", "paused", "incomplete", "failed"]) expect(selectionReason([row(phase)], true)).toBe(`evnxt-not-${phase}`);
  expect(selectionReason([row("completed", "list")], true)).toBe("evnxt-not-listMode");
  expect(selectionReason([row("completed", "compare")], true)).toBe("evnxt-not-noStartUrl");
  expect(selectionReason([row("completed"), row("completed")], true)).toBe("evnxt-select-one");
  expect(selectionReason([], true)).toBe("evnxt-select-one");
  expect(selectionReason([row("completed")], false)).toBe("err-evnxt-insufficient-scope");
});

// spec: CLOUD-012
it("Anteil in Prozent; Dringendes zuerst", () => {
  expect(percent(send())).toBe(25);
  expect(percent({ doneBytes: 1, totalBytes: null })).toBeNull();
  const waiting = send({ crawlId: "w", waiting: true });
  const running = send({ crawlId: "r" });
  const halted = send({ crawlId: "h", halted: { reason: "connection", until: null } });
  const question = send({ crawlId: "q", question: [{ kind: "siteCookie", table: "page_html", column: "html", count: 1 }] });
  expect(byUrgency([waiting, running, halted, question, send({ crawlId: "x", state: "sent" })]).map((s) => s.crawlId)).toEqual(["q", "h", "r", "w"]);
});
