// Unabhängige Abnahme M4-K08, Teil Release-Check (08 AI-025, Beschreibung Punkt 2 und Kriterium „Release-Check mit
// Prüfdatum 121 Tage vor dem Lauf → Abbruch mit Datei, Eintrag und Datum; 120 Tage → kein Abbruch“; AI-010/AI-011 zu
// `pricing.json`, `task-defaults.json` und `verified_at`). Geschrieben allein aus der Spec; geprüft wird das Skript
// `scripts/release/ai-data-age.mjs` als Kommandozeile (so wie der `prepare`-Job es aufruft) und der Schritt im Workflow.
// Eigene Fixtures: tests/fixtures/ai/k08-acceptance/. Nur Node-Bordmittel; YAML über `ruby -ryaml` (wie auf den Runnern).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const script = join(root, 'scripts/release/ai-data-age.mjs');
const fx = name => join(root, 'tests/fixtures/ai/k08-acceptance', name);
const REL_DEFAULTS = 'tests/fixtures/ai/k08-acceptance/release-defaults.json';
const REL_PRICING = 'tests/fixtures/ai/k08-acceptance/release-pricing.json';

/** Umgebung ohne Testuhr-Variablen und ohne GitHub-Variablen des aufrufenden Prozesses. */
function cleanEnv(extra = {}) {
  const env = { ...process.env };
  for (const k of Object.keys(env)) {
    if (k.startsWith('AI_DATA_AGE') || k.startsWith('GITHUB_') || k.startsWith('AI_CATALOG')) delete env[k];
  }
  return { ...env, ...extra };
}

function run(args, extraEnv = {}) {
  const r = spawnSync(process.execPath, [script, ...args], { cwd: root, env: cleanEnv(extraEnv), encoding: 'utf8', timeout: 60_000 });
  return { code: r.status, out: r.stdout ?? '', err: r.stderr ?? '', all: `${r.stdout ?? ''}\n${r.stderr ?? ''}` };
}

function tmp() {
  return mkdtempSync(join(tmpdir(), 'acc-k08-age-'));
}

function writeJson(dir, name, value) {
  const p = join(dir, name);
  writeFileSync(p, `${JSON.stringify(value, null, 2)}\n`);
  return p;
}

const readFx = name => JSON.parse(readFileSync(fx(name), 'utf8'));

/** UTC-Kalendertag ± n Tage als YYYY-MM-DD (unabhängig vom Skript gerechnet). */
function utcDayOffset(days, now = Date.now()) {
  const d = new Date(now);
  const base = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate());
  return new Date(base + days * 86_400_000).toISOString().slice(0, 10);
}

// ---------------------------------------------------------------------------------------------------------------------
// Grenze 120/121 Tage

test('120 Tage alt (Standardmodelle und verwendete Preise) → kein Abbruch', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const r = run(['--today', '2027-01-05', '--defaults', REL_DEFAULTS, '--pricing', REL_PRICING]);
  assert.equal(r.code, 0, r.all);
  assert.doesNotMatch(r.all, /acc-unused-old|acc-claude-unused/, 'nicht verwendete Einträge spielen keine Rolle');
});

test('121 Tage alt (Prüfdatum der Standardmodelle) → Abbruch mit Datei, Eintrag und Datum', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const r = run(['--today', '2027-01-06', '--defaults', REL_DEFAULTS, '--pricing', REL_PRICING]);
  assert.notEqual(r.code, 0, r.all);
  assert.match(r.all, /release-defaults\.json/, 'Datei genannt');
  assert.match(r.all, /acc-luna/, 'Eintrag (Standardmodell) genannt');
  assert.match(r.all, /2026-09-07/, 'Prüfdatum genannt');
});

test('121 Tage alt nur bei einem verwendeten Preiseintrag → Abbruch nennt pricing-Datei, Eintrag und Datum', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const dir = tmp();
  try {
    const defaults = readFx('release-defaults.json');
    defaults.verified_at = '2027-01-01';
    const pricing = readFx('release-pricing.json');
    for (const e of pricing.prices) if (e.verified_at === '2026-09-07' || e.verified_at === '2026-10-01') e.verified_at = '2027-01-01';
    pricing.prices.find(e => e.provider === 'anthropic' && e.model === 'acc-claude').verified_at = '2026-09-06';
    const d = writeJson(dir, 'acc-defaults.json', defaults);
    const p = writeJson(dir, 'acc-pricing-121.json', pricing);
    const r = run(['--today', '2027-01-05', '--defaults', d, '--pricing', p]);
    assert.notEqual(r.code, 0, r.all);
    assert.match(r.all, /acc-pricing-121\.json/, 'Datei der Preistabelle genannt');
    assert.match(r.all, /anthropic/);
    assert.match(r.all, /acc-claude/);
    assert.match(r.all, /messages/, 'Eintrag als (Anbieter, Modell, Endpunkt)');
    assert.match(r.all, /2026-09-06/, 'Prüfdatum genannt');
    assert.doesNotMatch(r.all, /acc-defaults\.json/, 'die Standardmodelle sind frisch und werden nicht bemängelt');
    // Gleiche Daten mit 120 Tagen → kein Abbruch.
    pricing.prices.find(e => e.provider === 'anthropic' && e.model === 'acc-claude').verified_at = '2026-09-07';
    writeJson(dir, 'acc-pricing-121.json', pricing);
    const ok = run(['--today', '2027-01-05', '--defaults', d, '--pricing', p]);
    assert.equal(ok.code, 0, ok.all);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('nicht verwendeter Preiseintrag mit altem Datum → kein Abbruch', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // release-pricing.json enthält acc-unused-old (2020-01-01), acc-claude-unused (121 Tage) und acc-luna über
  // chat-completions (2019) – keiner davon wird von einer Aufgabe über diesen Endpunkt verwendet (AI-010: Preisschlüssel
  // ist das Tripel).
  const r = run(['--today', '2026-12-31', '--defaults', REL_DEFAULTS, '--pricing', REL_PRICING]);
  assert.equal(r.code, 0, r.all);
  assert.doesNotMatch(r.all, /2020-01-01|2019-05-05/);
});

test('verwendeter Preiseintrag ohne Prüfdatum → kein stilles Bestehen (Abbruch mit Datei und Eintrag)', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // AI-010 (Nachtrag 25.11.2026): `verified_at` ist Pflicht. Ohne Datum ist das Alter nicht belegt; erwartet wird, dass der
  // Release-Check nicht durchwinkt (Auslegung, im Bericht als Unklarheit vermerkt).
  const dir = tmp();
  try {
    const pricing = readFx('release-pricing.json');
    delete pricing.prices.find(e => e.endpoint === 'decisions').verified_at;
    const p = writeJson(dir, 'acc-pricing-nodate.json', pricing);
    const r = run(['--today', '2026-12-31', '--defaults', REL_DEFAULTS, '--pricing', p]);
    assert.notEqual(r.code, 0, r.all);
    assert.match(r.all, /acc-pricing-nodate\.json/);
    assert.match(r.all, /acc-luna/);
    assert.match(r.all, /decisions/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('Standardmodelle ohne Prüfdatum → Abbruch mit Datei', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const dir = tmp();
  try {
    const defaults = readFx('release-defaults.json');
    delete defaults.verified_at;
    const d = writeJson(dir, 'acc-defaults-nodate.json', defaults);
    const r = run(['--today', '2026-12-31', '--defaults', d, '--pricing', REL_PRICING]);
    assert.notEqual(r.code, 0, r.all);
    assert.match(r.all, /acc-defaults-nodate\.json/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('Prüfdatum in der Zukunft → kein Abbruch, aber sichtbar gemeldet', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // Die Spec legt nichts fest („älter als 120 Tage“ trifft nicht zu); erwartet: kein Abbruch, kein stiller Durchlauf ohne
  // Hinweis auf das unplausible Datum (Unklarheit im Bericht).
  const dir = tmp();
  try {
    const pricing = readFx('release-pricing.json');
    pricing.prices.find(e => e.endpoint === 'responses' && e.model === 'acc-luna').verified_at = '2027-03-01';
    const p = writeJson(dir, 'acc-pricing-future.json', pricing);
    const r = run(['--today', '2027-01-05', '--defaults', REL_DEFAULTS, '--pricing', p]);
    assert.equal(r.code, 0, r.all);
    assert.match(r.all, /2027-03-01/, 'das Datum in der Zukunft erscheint in der Ausgabe');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------------------------------------------------
// Kalendergrenzen

test('Schaltjahr: Prüfdatum 2028-02-29 → 2028-06-28 (120 Tage) ok, 2028-06-29 (121 Tage) Abbruch', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const args = ['--defaults', fx('release-defaults-leap.json'), '--pricing', fx('release-pricing-leap.json')];
  const ok = run(['--today', '2028-06-28', ...args]);
  assert.equal(ok.code, 0, ok.all);
  const bad = run(['--today', '2028-06-29', ...args]);
  assert.notEqual(bad.code, 0, bad.all);
  assert.match(bad.all, /2028-02-29/);
  assert.match(bad.all, /acc-leap/);
});

test('Februarende ohne Schalttag: 2027-02-28 → 2027-06-28 (120 Tage) ok, 2027-06-29 Abbruch', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const args = ['--defaults', fx('release-defaults-feb.json'), '--pricing', fx('release-pricing-feb.json')];
  assert.equal(run(['--today', '2027-06-28', ...args]).code, 0);
  const bad = run(['--today', '2027-06-29', ...args]);
  assert.notEqual(bad.code, 0, bad.all);
  assert.match(bad.all, /2027-02-28/);
});

test('Jahreswechsel und Monatslängen: 2026-09-07 → 2027-01-05 sind 120 Tage (ok), 2027-01-06 Abbruch', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const args = ['--defaults', REL_DEFAULTS, '--pricing', REL_PRICING];
  assert.equal(run(['--today', '2027-01-05', ...args]).code, 0);
  assert.notEqual(run(['--today', '2027-01-06', ...args]).code, 0);
});

test('Zeitzone des Laufs: gleiche Entscheidung bei TZ=+14 und TZ=-11 (fester Prüftag)', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const args = ['--defaults', REL_DEFAULTS, '--pricing', REL_PRICING];
  for (const tz of ['Pacific/Kiritimati', 'Pacific/Pago_Pago', 'UTC', 'Europe/Berlin']) {
    assert.equal(run(['--today', '2027-01-05', ...args], { TZ: tz }).code, 0, `TZ=${tz}, 120 Tage`);
    assert.notEqual(run(['--today', '2027-01-06', ...args], { TZ: tz }).code, 0, `TZ=${tz}, 121 Tage`);
  }
});

test('Zeitzone des Laufs ohne Testuhr: Tag des Laufs ist derselbe Kalendertag bei TZ=+14 und TZ=-11', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // Ohne --today zählt der Tag des Release-Laufs. Ein Lauf in einer extremen Zeitzone darf das Alter nicht um einen Tag
  // verschieben: Fixture mit Prüfdatum genau 120 Tage vor dem heutigen UTC-Tag besteht, 121 Tage bricht ab – in beiden
  // Zeitzonen gleich. (Sehr knapp um Mitternacht UTC kann der Test nicht stabil sein; deshalb wird dann übersprungen.)
  const msToMidnight = 86_400_000 - (Date.now() % 86_400_000);
  if (msToMidnight < 120_000 || Date.now() % 86_400_000 < 120_000) return;
  const dir = tmp();
  try {
    const mk = age => {
      const day = utcDayOffset(-age);
      const defaults = readFx('release-defaults-leap.json');
      defaults.verified_at = day;
      const pricing = readFx('release-pricing-leap.json');
      pricing.prices[0].verified_at = day;
      return ['--defaults', writeJson(dir, `d-${age}.json`, defaults), '--pricing', writeJson(dir, `p-${age}.json`, pricing)];
    };
    const ok = mk(120);
    const bad = mk(121);
    const results = {};
    for (const tz of ['Pacific/Kiritimati', 'Pacific/Pago_Pago']) {
      results[tz] = [run(ok, { TZ: tz }).code, run(bad, { TZ: tz }).code];
    }
    assert.deepEqual(results['Pacific/Kiritimati'], results['Pacific/Pago_Pago'], JSON.stringify(results));
    assert.equal(results['Pacific/Kiritimati'][0], 0, '120 Tage → kein Abbruch');
    assert.notEqual(results['Pacific/Kiritimati'][1], 0, '121 Tage → Abbruch');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------------------------------------------------
// Echte Datendateien

test('echte Datendateien des Repos: heute grün', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const r = run([]);
  assert.equal(r.code, 0, r.all);
});

test('echte Datendateien des Repos: am geplanten Release-Tag 1.1 (2026-12-07) grün', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const r = run(['--today', '2026-12-07']);
  assert.equal(r.code, 0, r.all);
});

test('echte Datendateien: Ablauf genau nach 120 Tagen ab dem jüngsten Prüfdatum (Hinweis für die Release-Planung)', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // Ältestes Prüfdatum der Standardmodelle und ihrer verwendeten Preiseinträge, unabhängig vom Skript bestimmt.
  const defaults = JSON.parse(readFileSync(join(root, 'resources/ai/task-defaults.json'), 'utf8'));
  const pricing = JSON.parse(readFileSync(join(root, 'resources/ai/pricing.json'), 'utf8'));
  const used = new Set();
  for (const t of Object.values(defaults.tasks)) {
    for (const ref of [t.model, ...(t.fallback ?? [])]) if (ref) used.add(`${ref.provider}/${ref.model}/${ref.endpoint}`);
  }
  const dates = [defaults.verified_at];
  for (const e of pricing.prices) if (used.has(`${e.provider}/${e.model}/${e.endpoint}`)) dates.push(e.verified_at ?? pricing.verified_at);
  assert.ok(dates.every(d => /^\d{4}-\d{2}-\d{2}$/.test(d)), `alle Prüfdaten gesetzt: ${dates}`);
  const oldest = dates.sort()[0];
  const plus = n => new Date(Date.parse(`${oldest}T00:00:00Z`) + n * 86_400_000).toISOString().slice(0, 10);
  const last = run(['--today', plus(120)]);
  assert.equal(last.code, 0, `${plus(120)}: ${last.all}`);
  const first = run(['--today', plus(121)]);
  assert.notEqual(first.code, 0, `${plus(121)} muss abbrechen`);
  assert.match(first.all, new RegExp(oldest));
});

// ---------------------------------------------------------------------------------------------------------------------
// Workflow release.yml

function yaml(file) {
  const r = spawnSync('ruby', ['-ryaml', '-rjson', '-e', 'puts JSON.generate(YAML.load_file(ARGV[0]))', file], { encoding: 'utf8' });
  assert.equal(r.status, 0, `ruby -ryaml: ${r.stderr}`);
  return JSON.parse(r.stdout);
}

// Schritte des prepare-Jobs auf main vor K08 (Stand 3e6547c7), abgelesen aus `git show main:.github/workflows/release.yml`.
const PREPARE_BEFORE = [
  'actions/checkout@11d5960a326750d5838078e36cf38b85af677262',
  'actions/setup-node@49933ea5288caeca8642d1e84afbd3f7d6820020',
  'Versionsgleichstand und Tag prüfen',
  'Build-Nummer ermitteln (UI-127)',
  'Release-Notes vor dem Bauen prüfen (OUT-251)',
  'Release-Vertragstests',
];

test('release.yml: genau ein neuer Schritt im prepare-Job, er ruft den Release-Check ohne Ausnahme auf', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const wf = yaml(join(root, '.github/workflows/release.yml'));
  const steps = wf.jobs.prepare.steps;
  const names = steps.map(s => s.name ?? s.uses);
  const added = names.filter(n => !PREPARE_BEFORE.includes(n));
  assert.equal(added.length, 1, `neue Schritte: ${JSON.stringify(added)}`);
  assert.deepEqual(names.filter(n => PREPARE_BEFORE.includes(n)), PREPARE_BEFORE, 'bestehende Schritte unverändert in Reihenfolge');
  const step = steps.find(s => (s.name ?? s.uses) === added[0]);
  assert.match(step.run ?? '', /node\s+scripts\/release\/ai-data-age\.mjs/);
  assert.doesNotMatch(step.run ?? '', /--today|AI_DATA_AGE_TODAY|\|\|\s*true/, 'keine feste Uhr und kein Übergehen im Release');
  assert.equal(step['continue-on-error'], undefined, 'ein Fehler bricht den Lauf ab');
  assert.equal(step.if, undefined, 'läuft immer');
  assert.ok(!step.env || !Object.keys(step.env).some(k => k.startsWith('AI_DATA_AGE')), 'keine Testuhr in der Umgebung');
  // Node ist vorher eingerichtet; alle Bau-Jobs hängen (mittelbar) am prepare-Job.
  const iNode = names.findIndex(n => String(n).startsWith('actions/setup-node@'));
  assert.ok(iNode >= 0 && iNode < names.indexOf(added[0]), 'setup-node vor dem Check');
  for (const [id, job] of Object.entries(wf.jobs)) {
    if (id === 'prepare') continue;
    assert.ok(job.needs, `Job ${id} hängt von einem anderen Job ab`);
  }
});
