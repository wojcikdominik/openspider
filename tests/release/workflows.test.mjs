// Wächter für die Workflow-Dateien (fix-budget-lane, 30.11.2026): Ein ungültiges YAML startet einen Workflow gar nicht
// („workflow file issue“) und fällt erst nach dem Push auf. Anlass: zwei einzeilige `run:`-Werte in ci.yml endeten auf
// `zeitbudget::`; ein Klartext-Wert mit abschließendem Doppelpunkt ist in YAML ein Schlüssel.
//
// 1. Zeilenmuster (immer): ein einzeiliger `run:`-Wert ohne Anführungszeichen und ohne `|`/`>` darf weder auf `:` enden noch
//    `: ` enthalten (beides beginnt in YAML eine Zuordnung).
// 2. Vollständiges Parsen, sofern ein YAML-Parser ohne neue npm-Abhängigkeit bereitsteht: Ruby (Psych) ist auf macOS und auf
//    den GitHub-Runnern Ubuntu vorinstalliert. Fehlt `ruby`, wird der Teil übersprungen und das im Testprotokoll vermerkt.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const dir = join(root, '.github/workflows');
const workflows = readdirSync(dir).filter(name => /\.ya?ml$/.test(name)).sort();

/** Einzeilige `run:`-Werte (Klartext), die YAML als Zuordnung liest. */
export function plainRunProblems(text) {
  const problems = [];
  text.split('\n').forEach((line, index) => {
    const m = /^\s*(?:- )?run:[ \t]+(.*)$/.exec(line);
    if (!m) return;
    const value = m[1].replace(/\s+#.*$/, '').trimEnd();
    if (value === '' || /^[|>'"]/.test(value)) return;
    if (value.endsWith(':') || value.includes(': ')) problems.push(`${index + 1}: ${line.trim()}`);
  });
  return problems;
}

test('Workflow-Wächter: das Zeilenmuster erkennt den Fehler vom 30.11.2026 (Selbsttest)', () => {
  assert.deepEqual(plainRunProblems('      - name: x\n        run: cargo test -- --skip zeitbudget::\n'), ['2: run: cargo test -- --skip zeitbudget::']);
  assert.deepEqual(plainRunProblems('        run: echo a: b\n'), ['1: run: echo a: b']);
  assert.deepEqual(plainRunProblems('        run: "cargo test -- --skip zeitbudget::"\n        run: |\n          x: y\n'), []);
  assert.deepEqual(plainRunProblems('        run: npm run -w apps/desktop test # Kommentar: egal\n'), []);
});

test('Workflow-Wächter: kein einzeiliger run-Wert endet auf „:“ oder enthält „: “', () => {
  assert.ok(workflows.length > 20, `zu wenige Workflows gefunden: ${workflows.length}`);
  const problems = workflows.flatMap(name => plainRunProblems(readFileSync(join(dir, name), 'utf8')).map(p => `${name}:${p}`));
  assert.deepEqual(problems, [], 'Wert in Anführungszeichen setzen oder als Block (`run: |`) schreiben');
});

const ruby = spawnSync('ruby', ['-e', 'exit 0']);
test('Workflow-Wächter: jede Workflow-Datei ist gültiges YAML (Ruby/Psych)', { skip: ruby.error ? 'ruby nicht verfügbar – nur das Zeilenmuster geprüft' : false }, () => {
  // Ab Psych 4 (Ruby ≥ 3.1, GitHub-Runner) lädt `YAML.load_file` ohne Aliase und bräche an den Ankern der Pfadlisten
  // (`&ui-paths`/`*ui-paths`) mit Psych::AliasesNotEnabled ab; `unsafe_load_file` liest sie wie Psych 3 (macOS: Ruby 2.6).
  const script = 'require "yaml"; bad = ARGV.reject { |f| begin; YAML.respond_to?(:unsafe_load_file) ? YAML.unsafe_load_file(f) : YAML.load_file(f); true; rescue Psych::Exception => e; warn "#{f}: #{e.message}"; false; end }; puts bad; exit(bad.empty? ? 0 : 1)';
  const result = spawnSync('ruby', ['-e', script, ...workflows.map(name => join(dir, name))], { encoding: 'utf8' });
  assert.equal(result.status, 0, `ungültiges YAML:\n${result.stdout}\n${result.stderr}`);
});
