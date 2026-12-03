// Release-Check aus 08 AI-025 (Paket M4-K08): scripts/release/ai-data-age.mjs bricht ab, wenn ein Standardmodell oder
// ein verwendeter Preiseintrag ein Prüfdatum `verified_at` hat, das am Tag des Laufs älter als 120 Tage ist; die Meldung
// nennt Datei, Eintrag und Prüfdatum. Feste Testuhr über `--today` bzw. AI_DATA_AGE_TODAY. Testfixture aus der Spec:
// tests/fixtures/ai/pricing-test.json (alle Einträge mit Prüfdatum 2026-11-09).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { dataAgeProblems } from '../../scripts/release/ai-data-age.mjs';
import { parseDay } from '../../scripts/ai/catalog-data.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const script = join(root, 'scripts/release/ai-data-age.mjs');
const PRICING_TEST = 'tests/fixtures/ai/pricing-test.json';
const readJson = file => JSON.parse(readFileSync(resolve(root, file), 'utf8'));

/** Standardmodelle zur Fixture: nutzen die beiden OpenAI-Einträge von pricing-test.json, nicht `mock-claude`. */
function testDefaults(verifiedAt) {
  return {
    test_only: true,
    models_status: 'confirmed',
    source_url: 'docs/spec/08-ai.md',
    verified_at: verifiedAt,
    tasks: {
      decision: { reasoning: 'off', answer_tokens: 'decision-w', model: { provider: 'openai', model: 'gpt-6-luna', endpoint: 'decisions' }, fallback: [{ provider: 'openrouter', model: 'openai/gpt-6-luna', endpoint: 'chat-completions' }] },
      'suggest-title': { reasoning: 'off', answer_tokens: 512, model: { provider: 'openai', model: 'gpt-6-luna', endpoint: 'responses' }, fallback: [] },
    },
  };
}

function tempDefaults(t, verifiedAt) {
  const dir = mkdtempSync(join(tmpdir(), 'openspider-ai-data-age-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'task-defaults.json');
  writeFileSync(file, JSON.stringify(testDefaults(verifiedAt)));
  return { dir, file };
}

function cleanEnv(extra = {}) {
  const env = { ...process.env };
  for (const key of Object.keys(env)) if (key.startsWith('GITHUB_') || key === 'AI_DATA_AGE_TODAY') delete env[key];
  return { ...env, ...extra };
}

const run = (args, env) => spawnSync(process.execPath, [script, ...args], { cwd: root, encoding: 'utf8', env: cleanEnv(env) });

// spec: AI-025 [M4]
test('Release-Check gegen pricing-test.json: Prüfdatum 120 Tage vor dem Lauf → kein Abbruch, 121 Tage → Abbruch mit Datei, Eintrag und Datum', t => {
  // Standardmodelle am 2026-11-20 geprüft, Preise der Fixture am 2026-11-09: unterschiedliche Prüfdaten.
  const { file } = tempDefaults(t, '2026-11-20');
  assert.equal(readJson(PRICING_TEST).prices.find(p => p.model === 'gpt-6-luna').verified_at, '2026-11-09');
  // 2026-11-09 + 120 Tage = 2027-03-09.
  let result = run(['--today', '2027-03-09', '--defaults', file, '--pricing', PRICING_TEST]);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /^Prüfdatum der KI-Daten: 3 Standardmodelle und ihre Preiseinträge höchstens 120 Tage alt \(Prüftag 2027-03-09\)\.$/m);
  // 121 Tage: Abbruch, je verwendetem Preiseintrag eine Zeile mit Datei, Eintrag und Prüfdatum.
  result = run(['--today', '2027-03-10', '--defaults', file, '--pricing', PRICING_TEST]);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /^Prüfdatum der KI-Daten älter als 120 Tage oder fehlend \(AI-025\):$/m);
  const lines = result.stderr.split('\n').filter(line => line.startsWith('  '));
  assert.deepEqual(lines, [
    '  tests/fixtures/ai/pricing-test.json: Preiseintrag openai/gpt-6-luna/decisions – Prüfdatum 2026-11-09 ist 121 Tage alt (höchstens 120 Tage, Prüftag 2027-03-10)',
    '  tests/fixtures/ai/pricing-test.json: Preiseintrag openai/gpt-6-luna/responses – Prüfdatum 2026-11-09 ist 121 Tage alt (höchstens 120 Tage, Prüftag 2027-03-10)',
  ]);
  assert.doesNotMatch(result.stderr, /mock-claude/, 'nicht verwendeter Preiseintrag zählt nicht');
  assert.doesNotMatch(result.stderr, /    at /, 'kein Stacktrace');
});

// spec: AI-025 [M4]
test('Release-Check: Prüfdatum der Standardmodelle (task-defaults.json) 121 Tage alt → Abbruch je Standardmodell, 120 → kein Abbruch', t => {
  const { file } = tempDefaults(t, '2026-11-20');
  const shown = file; // Pfad wie übergeben
  // Preise mit Prüfdatum am Lauftag, damit nur die Standardmodelle zählen.
  const pricing = join(dirname(file), 'pricing.json');
  const fixture = readJson(PRICING_TEST);
  fixture.prices = fixture.prices.map(p => ({ ...p, verified_at: '2027-03-21' }));
  writeFileSync(pricing, JSON.stringify(fixture));
  assert.equal(run(['--today', '2027-03-20', '--defaults', file, '--pricing', pricing]).status, 0);
  const result = run(['--today', '2027-03-21', '--defaults', file, '--pricing', pricing]);
  assert.equal(result.status, 1);
  const lines = result.stderr.split('\n').filter(line => line.startsWith('  '));
  assert.deepEqual(lines, [
    `  ${shown}: Standardmodell openai/gpt-6-luna/decisions (tasks.decision.model) – Prüfdatum 2026-11-20 ist 121 Tage alt (höchstens 120 Tage, Prüftag 2027-03-21)`,
    `  ${shown}: Standardmodell openrouter/openai/gpt-6-luna/chat-completions (tasks.decision.fallback[0]) – Prüfdatum 2026-11-20 ist 121 Tage alt (höchstens 120 Tage, Prüftag 2027-03-21)`,
    `  ${shown}: Standardmodell openai/gpt-6-luna/responses (tasks.suggest-title.model) – Prüfdatum 2026-11-20 ist 121 Tage alt (höchstens 120 Tage, Prüftag 2027-03-21)`,
  ]);
});

// spec: AI-025 [M4]
test('Release-Check: feste Testuhr auch über AI_DATA_AGE_TODAY; ungültige Testuhr ist ein Fehler', t => {
  const { file } = tempDefaults(t, '2026-11-20');
  assert.equal(run(['--defaults', file, '--pricing', PRICING_TEST], { AI_DATA_AGE_TODAY: '2027-03-09' }).status, 0);
  assert.equal(run(['--defaults', file, '--pricing', PRICING_TEST], { AI_DATA_AGE_TODAY: '2027-03-10' }).status, 1);
  const bad = run(['--today', '2027-02-30', '--defaults', file, '--pricing', PRICING_TEST]);
  assert.equal(bad.status, 1);
  assert.match(bad.stderr, /Ungültiger Prüftag „2027-02-30“/);
});

// spec: AI-025 [M4]
test('Release-Check: Preiseintrag ohne eigenes Prüfdatum erbt das der Tabelle; fehlt es ganz, bricht der Lauf ab', () => {
  const today = parseDay('2027-03-09');
  const defaults = testDefaults('2026-11-20');
  const pricing = readJson(PRICING_TEST);
  const inherited = { ...pricing, prices: pricing.prices.map(({ verified_at, ...rest }) => rest) };
  assert.deepEqual(dataAgeProblems({ defaults, pricing: inherited, pricingFile: PRICING_TEST, today }).problems, []);
  const later = dataAgeProblems({ defaults, pricing: inherited, pricingFile: PRICING_TEST, today: today + 1 }).problems;
  assert.deepEqual(later.map(p => [p.file, p.entry, p.verifiedAt]), [
    [PRICING_TEST, 'Preiseintrag openai/gpt-6-luna/decisions', '2026-11-09'],
    [PRICING_TEST, 'Preiseintrag openai/gpt-6-luna/responses', '2026-11-09'],
  ]);
  const { verified_at, ...withoutDate } = inherited;
  const missing = dataAgeProblems({ defaults, pricing: withoutDate, pricingFile: PRICING_TEST, today }).problems;
  assert.deepEqual(missing.map(p => p.message), [
    `${PRICING_TEST}: Preiseintrag openai/gpt-6-luna/decisions – Prüfdatum fehlt oder ist ungültig (null)`,
    `${PRICING_TEST}: Preiseintrag openai/gpt-6-luna/responses – Prüfdatum fehlt oder ist ungültig (null)`,
  ]);
});

// spec: AI-025 [M4]
test('Release-Check: Prüfdatum in der Zukunft → nur Warnung, kein Abbruch', t => {
  const { file } = tempDefaults(t, '2026-12-24');
  const result = run(['--today', '2026-12-01', '--defaults', file, '--pricing', PRICING_TEST], { GITHUB_ACTIONS: 'true' });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /^::warning title=Prüfdatum KI-Daten::.*Prüfdatum 2026-12-24 liegt nach dem Prüftag 2026-12-01$/m);
});

// spec: AI-025 [M4]
test('Release-Check in GitHub Actions: je Befund eine ::error-Annotation und ein Abschnitt in der Zusammenfassung', t => {
  const { dir, file } = tempDefaults(t, '2026-11-20');
  const summary = join(dir, 'summary.md');
  writeFileSync(summary, '');
  const result = run(['--today', '2027-03-10', '--defaults', file, '--pricing', PRICING_TEST], { GITHUB_ACTIONS: 'true', GITHUB_STEP_SUMMARY: summary });
  assert.equal(result.status, 1);
  const annotations = result.stdout.split('\n').filter(line => line.startsWith('::error title=Prüfdatum KI-Daten::'));
  assert.equal(annotations.length, 2);
  assert.match(annotations[0], /tests\/fixtures\/ai\/pricing-test\.json: Preiseintrag openai\/gpt-6-luna\/decisions – Prüfdatum 2026-11-09/);
  assert.match(readFileSync(summary, 'utf8'), /\*\*Prüfdatum KI-Daten \(AI-025\):\*\*/);
});

// spec: AI-025 [M4]
test('Ausgelieferte Daten: Release-Check grün bis 120 Tage nach dem ältesten Prüfdatum, danach rot (ohne Argumente: resources/ai)', () => {
  const defaults = readJson('resources/ai/task-defaults.json');
  const pricing = readJson('resources/ai/pricing.json');
  const dates = [defaults.verified_at, ...pricing.prices.map(p => p.verified_at ?? pricing.verified_at)].map(parseDay);
  const day = d => new Date(d * 86_400_000).toISOString().slice(0, 10);
  const oldest = Math.min(...dates);
  const newest = Math.max(...dates);
  // Am Tag des jüngsten Prüfdatums (kein Prüfdatum in der Zukunft) ist der Lauf grün.
  let result = run(['--today', day(newest)]);
  assert.equal(result.status, 0, result.stderr);
  assert.doesNotMatch(result.stdout, /Warnung/);
  assert.equal(run(['--today', day(oldest + 120)]).status, 0);
  result = run(['--today', day(oldest + 121)]);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /resources\/ai\/(task-defaults|pricing)\.json: /);
});

// spec: AI-025 [M4]
test('release.yml: der prepare-Job ruft den Release-Check vor dem Bauen auf (nach den Notes, vor den Vertragstests)', () => {
  const workflow = readFileSync(join(root, '.github/workflows/release.yml'), 'utf8');
  const prepare = workflow.split('\n  prepare:\n')[1].split('\n  macos:\n')[0];
  const step = '      - name: Prüfdatum der KI-Daten prüfen (AI-025)\n        run: node scripts/release/ai-data-age.mjs\n';
  assert.ok(prepare.includes(step), 'Schritt im prepare-Job');
  assert.equal(workflow.split('scripts/release/ai-data-age.mjs').length, 2, 'genau ein Aufruf');
  assert.ok(prepare.indexOf(step) > prepare.indexOf('Release-Notes vor dem Bauen prüfen (OUT-251)'));
  assert.ok(prepare.indexOf(step) < prepare.indexOf('Release-Vertragstests'));
  // Alle Bau-Jobs hängen an prepare; ein roter Release-Check verhindert das Bauen.
  for (const job of ['licenses', 'macos', 'windows']) {
    assert.match(workflow, new RegExp(`\\n  ${job}:\\n(?:    [^\\n]*\\n)*?    needs: prepare\\n`), job);
  }
  // Der Schritt läuft so, wie GitHub Actions ihn ausführt, mit den ausgelieferten Daten am Tag des jüngsten Prüfdatums.
  const pricing = readJson('resources/ai/pricing.json');
  const newest = [readJson('resources/ai/task-defaults.json').verified_at, ...pricing.prices.map(p => p.verified_at)].sort().at(-1);
  const result = spawnSync(process.execPath, ['scripts/release/ai-data-age.mjs'], { cwd: root, encoding: 'utf8', env: cleanEnv({ AI_DATA_AGE_TODAY: newest }) });
  assert.equal(result.status, 0, result.stderr);
});
