// Wächter der Zeitbudget-Spur (fix-budget-lane, Entscheidung des Nutzers vom 30.11.2026; läuft in `npm run check:static`): Ein Test,
// der eine gemessene Dauer gegen eine feste Grenze prüft oder eine Erwartung mit einer Frist von höchstens 3 s stellt, gehört in die
// Zeitbudget-Spur – Playwright mit `{ tag: "@zeitbudget" }` (Projekt `<engine>-perf`, ein Worker), Vitest als `*.zeitbudget.test.ts`
// (`npm run test:zeitbudget`, seriell). Dieser Test meldet solche Stellen außerhalb der Spur. Er erkennt die üblichen Formen
// (`toBeLessThan…` auf Zeitwerten, `{ timeout: n }` mit n ≤ 3000); was er nicht erkennt, prüft das Review. Ausnahmen stehen unten
// mit Grund.
import { describe, expect, it } from "vitest";

const e2e = import.meta.glob<string>(["/e2e/**/*.{ts,tsx}"], { query: "?raw", import: "default", eager: true });
const unit = import.meta.glob<string>(["/src/**/*.test.{ts,tsx}", "!/src/ui/static/zeitbudget.test.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
});

/** Dateien außerhalb von `npm run e2e` bzw. `npm run test`, die ihre Messungen ohnehin allein ausführen. */
const SKIP_FILES: { pattern: RegExp; reason: string }[] = [
  { pattern: /^\/e2e\/perf\//, reason: "Benchmarks der U31-Messumgebung: eigene Konfiguration, nicht Teil von `npm run e2e`" },
  { pattern: /^\/e2e\/grid\//, reason: "Grid-Gate: eigene Konfiguration (`spike-grid.yml`, `--workers=1`), Budgets nur mit OS_GRID_STRICT_BUDGETS=1" },
  { pattern: /^\/e2e\/acceptance\/livedetail-budget\.spec\.ts$/, reason: "Projekt `<engine>-nightly`, läuft nächtlich mit `--workers=1` (ui-nightly.yml)" },
  { pattern: /\.zeitbudget\.test\.tsx?$/, reason: "Vitest-Zeitbudget-Spur (`npm run test:zeitbudget`)" },
];

/** Einzelne Stellen, die das Muster treffen, aber kein Budget außerhalb der Spur sind (Datei + eindeutiger Ausschnitt der Zeile). */
const ALLOWED: { file: string; snippet: string; reason: string }[] = [
  {
    file: "/e2e/mcp/bridge.spec.ts",
    snippet: "toBeAttached({ timeout: 1_000 })",
    reason: "Hilfsfunktion `status`; sie wird nur aus den beiden `@zeitbudget`-Tests der Datei aufgerufen",
  },
  {
    file: "/e2e/sidebar/sidebar.spec.ts",
    snippet: '"Counting filters: 9 of 31 tabs")).toBeVisible({ timeout: 1000 })',
    reason: "Wartepunkt: steht in `toPass()` und wird bis zu dessen Frist wiederholt",
  },
  {
    file: "/e2e/sidebar-chart/sidebar-chart.spec.ts",
    snippet: 'getByRole("table", { name: "Summary" })).toBeVisible({ timeout: 1000 })',
    reason: "Wartepunkt: steht in `toPass()` und wird bis zu dessen Frist wiederholt",
  },
];

const TIMING = /(?:^|[^A-Za-z0-9_])(?:ms|\w+Ms|\w+_MS|\w+_ms|\w*[Ll]atenc\w*|\w*[Ee]lapsed\w*|took|\w*[Dd]uration\w*|median)(?![A-Za-z0-9_])|Date\.now\(\)|performance\.now\(\)|\b\w+At\s*-\s*\w+/;

type Hit = { file: string; line: number; text: string; kind: string };

/** Code-Maske: Strings, Template-Literale und Kommentare durch Leerzeichen ersetzt (Zeilenumbrüche bleiben). */
function codeOnly(src: string): string {
  let out = "";
  let i = 0;
  while (i < src.length) {
    const c = src[i]!;
    if (src.startsWith("//", i)) {
      const end = src.indexOf("\n", i);
      const stop = end < 0 ? src.length : end;
      out += " ".repeat(stop - i);
      i = stop;
    } else if (src.startsWith("/*", i)) {
      const end = src.indexOf("*/", i + 2);
      const stop = end < 0 ? src.length : end + 2;
      out += src.slice(i, stop).replace(/[^\n]/g, " ");
      i = stop;
    } else if (c === '"' || c === "'" || c === "`") {
      let j = i + 1;
      while (j < src.length && src[j] !== c) j += src[j] === "\\" ? 2 : 1;
      out += c + src.slice(i + 1, j).replace(/[^\n]/g, " ") + c;
      i = j + 1;
    } else {
      out += c;
      i += 1;
    }
  }
  return out;
}

type Block = { start: number; end: number; header: string };

/** Aufrufe `test("…"`, `test.describe("…"`, `it("…"`, `describe("…"` mit ihrem Bereich bis zur schließenden Klammer. */
function blocks(src: string, code: string): Block[] {
  const found: Block[] = [];
  const re = /(?:^|[\s;(])(?:test|it|describe)(?:\.(?:describe|serial|parallel|only|skip|fixme|fail|concurrent))*\(\s*["'`]/g;
  for (let m = re.exec(src); m; m = re.exec(src)) {
    const open = m.index + m[0].lastIndexOf("(");
    if (code[open] !== "(") continue;
    let depth = 0;
    let end = open;
    for (; end < code.length; end++) {
      if (code[end] === "(") depth++;
      else if (code[end] === ")" && --depth === 0) break;
    }
    const arrow = src.indexOf("=>", open);
    found.push({ start: open, end, header: src.slice(open, arrow < 0 ? end : Math.min(arrow, end)) });
  }
  return found;
}

function hits(file: string, src: string): Hit[] {
  const code = codeOnly(src);
  const lineOf = (offset: number) => src.slice(0, offset).split("\n").length;
  const lineText = (offset: number) => src.split("\n")[lineOf(offset) - 1]!.trim();
  const out: Hit[] = [];
  for (const m of code.matchAll(/\.toBeLessThan(?:OrEqual)?\(/g)) {
    const at = m.index ?? 0;
    const before = code.lastIndexOf("expect", at);
    const close = code.indexOf(")", at + m[0].length);
    const statement = src.slice(before < 0 ? Math.max(0, at - 400) : before, close < 0 ? at + 200 : close + 1);
    if (TIMING.test(statement)) out.push({ file, line: lineOf(at), text: lineText(at), kind: "Zeitvergleich" });
  }
  // Frist-Werte stehen im Code, nicht in Strings: in der Maske suchen, Zahl aus dem Quelltext lesen.
  for (const m of code.matchAll(/\btimeout:\s*([\d_]+)\s*(?=[,})\n])/g)) {
    const at = m.index ?? 0;
    const value = Number(m[1]!.replace(/_/g, ""));
    if (value <= 3000) out.push({ file, line: lineOf(at), text: lineText(at), kind: `Frist ${value} ms` });
  }
  const scopes = blocks(src, code);
  return out.filter((hit) => {
    const offset = src.split("\n").slice(0, hit.line - 1).join("\n").length + 1;
    const enclosing = scopes.filter((b) => b.start <= offset && offset <= b.end);
    if (enclosing.some((b) => b.header.includes("@zeitbudget"))) return false;
    return !ALLOWED.some((a) => a.file === file && hit.text.includes(a.snippet));
  });
}

describe("Zeitbudget-Spur: kein Zeitbudget außerhalb der Spur (fix-budget-lane)", () => {
  it("Playwright: Zeitvergleiche und Fristen ≤ 3 s nur in Tests mit Tag @zeitbudget", () => {
    const files = Object.entries(e2e).filter(([file]) => !SKIP_FILES.some((s) => s.pattern.test(file)));
    expect(files.length).toBeGreaterThan(50);
    const found = files.flatMap(([file, src]) => hits(file, src)).map((h) => `${h.file}:${h.line} (${h.kind}): ${h.text}`);
    expect(found, "Zeitbudget außerhalb der Spur: Test mit { tag: \"@zeitbudget\" } kennzeichnen (CLAUDE.md, Zeitbudgets)").toEqual([]);
  });

  it("Playwright: der Tag steht am Test, nicht an einer Gruppe (os-parity coverage findet sonst den Titel nicht)", () => {
    const grouped = Object.entries(e2e).flatMap(([file, src]) =>
      [...src.matchAll(/test\.describe(?:\.\w+)*\(\s*["'`][^\n]*@zeitbudget/g)].map((m) => `${file}:${src.slice(0, m.index ?? 0).split("\n").length}`),
    );
    expect(grouped).toEqual([]);
  });

  it("Vitest: Zeitvergleiche gegen die Wanduhr nur in *.zeitbudget.test.ts", () => {
    const files = Object.entries(unit).filter(([file]) => !SKIP_FILES.some((s) => s.pattern.test(file)));
    expect(files.length).toBeGreaterThan(50);
    const found = files
      .flatMap(([file, src]) => (/performance\.now\(\)|Date\.now\(\)/.test(src) && !/useFakeTimers/.test(src) ? hits(file, src) : []))
      .filter((h) => h.kind === "Zeitvergleich")
      .map((h) => `${h.file}:${h.line}: ${h.text}`);
    expect(found, "Wanduhr-Budget außerhalb der Spur: in eine Datei *.zeitbudget.test.ts verschieben (CLAUDE.md, Zeitbudgets)").toEqual([]);
  });

  it("erkennt die Formen der Bestandsaufnahme und lässt getaggte Tests durch (Selbsttest)", () => {
    const untagged = [
      'test("a", async ({ page }) => {',
      "  const latency = await measure();",
      "  expect(latency).toBeLessThanOrEqual(3000);",
      '  await expect(page.getByRole("grid")).toContainText(base, { timeout: 1000 });',
      "  expect(changedAt - started).toBeLessThanOrEqual(200);",
      "  expect(result.externalMs).toBeLessThan(300);",
      "  expect(Math.abs(box.x - 10)).toBeLessThanOrEqual(1);",
      "  await expect(x).toBeVisible({ timeout: 30_000 });",
      "});",
    ].join("\n");
    expect(hits("/e2e/x.spec.ts", untagged).map((h) => h.line).sort((a, b) => a - b)).toEqual([3, 4, 5, 6]);
    const tagged = untagged.replace('test("a", async', 'test("a", { tag: "@zeitbudget" }, async');
    expect(hits("/e2e/x.spec.ts", tagged)).toEqual([]);
    const described = `test.describe("g", { tag: "@zeitbudget" }, () => {\n${untagged}\n});`;
    expect(hits("/e2e/x.spec.ts", described)).toEqual([]);
  });

  it("jede Ausnahme trifft noch genau eine Stelle", () => {
    for (const a of ALLOWED) {
      const src = e2e[a.file];
      expect(src, a.file).toBeDefined();
      expect(src!.split(a.snippet).length - 1, `${a.file}: ${a.snippet}`).toBe(1);
    }
  });
});
