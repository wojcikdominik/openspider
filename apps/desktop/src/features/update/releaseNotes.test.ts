// OUT-257: embedded notes, SemVer order and the choice of versions. Fixtures: tests/fixtures/out-whatsnew/notes.
import { readdirSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { notesForLanguage } from "./notes";
import { compareVersions, detailedNotes, embedded, releaseNotes, versionsToShow } from "./releaseNotes";
import beta4 from "../../../../../tests/fixtures/out-whatsnew/notes/1.0.0-beta.4.md?raw";
import beta3 from "../../../../../tests/fixtures/out-whatsnew/notes/1.0.0-beta.3.md?raw";

const ORDER = ["1.0.0-beta.2", "1.0.0-beta.3", "1.0.0-beta.4", "1.0.0-beta.10", "1.0.0-rc.1", "1.0.0", "1.0.1", "1.1.0-beta.1", "1.1.0", "1.10.0"];

// spec: OUT-257
it("orders versions by SemVer precedence, pre-releases included, and ignores build metadata", () => {
  for (const [i, a] of ORDER.entries()) for (const [j, b] of ORDER.entries()) expect(compareVersions(a, b), `${a} / ${b}`).toBe(Math.sign(i - j));
  expect(compareVersions("1.0.0+a", "1.0.0+b")).toBe(0);
  expect(compareVersions("1.0.0-beta", "1.0.0-beta.1")).toBe(-1);
  expect(compareVersions("1.0.0-1", "1.0.0-beta")).toBe(-1);
  expect(compareVersions("vier", "1.0.0")).toBeNull();
});

// spec: OUT-257
it("shows all versions after the previous one up to the current one, newest first", () => {
  expect(versionsToShow(ORDER, "1.0.0-beta.4", "1.0.0-beta.3")).toEqual(["1.0.0-beta.4"]);
  expect(versionsToShow(ORDER, "1.0.0-beta.4", "1.0.0-beta.2")).toEqual(["1.0.0-beta.4", "1.0.0-beta.3"]);
  expect(versionsToShow(ORDER, "1.0.0", "1.0.0-beta.3")).toEqual(["1.0.0", "1.0.0-rc.1", "1.0.0-beta.10", "1.0.0-beta.4"]);
  // Unknown previous version (transition) and the menu: only the current version.
  expect(versionsToShow(ORDER, "1.0.0-beta.4", null)).toEqual(["1.0.0-beta.4"]);
  // No notes for the current version: no dialog, even if notes of skipped versions exist.
  expect(versionsToShow(ORDER, "1.0.2", "1.0.0")).toEqual([]);
});

// spec: OUT-257
// spec: OUT-251
it("takes the detailed notes, not the short section of the update dialog, in both languages", () => {
  const detailed = detailedNotes(beta4);
  expect(detailed).not.toMatch(/Short point|Kurzer Punkt|<!--/);
  expect(notesForLanguage(detailed, "en")).toContain("Summary of 1.0.0-beta.4.");
  expect(notesForLanguage(detailed, "en")).not.toMatch(/Zusammenfassung|Ausführlicher/);
  expect(notesForLanguage(detailed, "de")).toContain("Zusammenfassung von 1.0.0-beta.4.");
  expect(notesForLanguage(detailed, "de")).not.toMatch(/Summary|Detailed/);
  expect(detailedNotes(beta4.replaceAll("\n", "\r\n"))).toBe(detailed);
  // Older documents without that section stay complete.
  expect(detailedNotes(beta3)).toBe(beta3.trim());
});

// spec: OUT-257
it("embeds every checked-in notes document at build time", async () => {
  const files = readdirSync("../../docs/release/notes").filter(f => f.endsWith(".md")).map(f => f.slice(0, -3));
  expect([...embedded.loaders.keys()].sort()).toEqual([...files].sort());
  for (const version of files) {
    const [note, ...rest] = await releaseNotes(version, null);
    expect(rest).toEqual([]);
    expect(note?.version).toBe(version);
    expect(note?.source).toBe(detailedNotes(readFileSync(`../../docs/release/notes/${version}.md`, "utf8")));
    for (const lang of ["de", "en"]) expect(notesForLanguage(note!.source, lang), `${version} ${lang}`).not.toBe("");
  }
});
