// Tests des wöchentlichen KI-Katalog-Checks (08 AI-025, Paket M4-K08): scripts/ai/catalog-check.mjs gegen die
// aufgezeichneten Modelllisten des ai-mock (fixtures/mock-models, Wiedergabe mit Request-Log in mock-replay.mjs) und die
// Fixtures fixtures/task-defaults-mock.json, fixtures/pricing-mock.json. Nie gegen echte Anbieter (M4 E6); die
// Schlüssel sind Platzhalter. Das Issue wird nicht geöffnet, sondern als „würde öffnen: Titel/Text“ geprüft.
//
// Prüftag (Testuhr) ist der Aufnahmetag der Modelllisten: Der ai-mock setzt die Abschaltdaten relativ zu „heute“
// (30 Tage, 200 Tage, null), die Aufnahme hält sie fest.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { compareCatalog, expiryDay, fetchModelList, issueText, baseUrl, normalizeModelList, runCheck, PROVIDERS, ProviderError } from '../../scripts/ai/catalog-check.mjs';
import { createServer } from 'node:http';
import { defaultModelRefs, parseDay } from '../../scripts/ai/catalog-data.mjs';
import { recordedList, recordedOn, startReplay } from './mock-replay.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const script = join(root, 'scripts/ai/catalog-check.mjs');
const DEFAULTS = join(here, 'fixtures/task-defaults-mock.json');
const PRICING = join(here, 'fixtures/pricing-mock.json');
const KEYS = { AI_CATALOG_ANTHROPIC_API_KEY: 'fixture-key', AI_CATALOG_OPENAI_API_KEY: 'fixture-key', AI_CATALOG_OPENROUTER_API_KEY: 'fixture-key' };
const readJson = file => JSON.parse(readFileSync(file, 'utf8'));
const today = recordedOn();

/** Umgebung des Kindprozesses ohne geerbte Secrets und ohne GitHub-Ausgaben des umgebenden Laufs. */
function cleanEnv(extra) {
  const env = { ...process.env };
  for (const key of Object.keys(env)) if (key.startsWith('AI_CATALOG_') || key.startsWith('GITHUB_')) delete env[key];
  return { ...env, ...extra };
}

/** Startet den Check als Kindprozess (asynchron, damit die Wiedergabe im selben Prozess antworten kann). */
function runCli(args, env) {
  return new Promise((resolvePromise, reject) => {
    const child = spawn(process.execPath, [script, '--today', today, ...args], { cwd: root, env: cleanEnv(env) });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', chunk => { stdout += chunk; });
    child.stderr.on('data', chunk => { stderr += chunk; });
    child.on('error', reject);
    child.on('close', status => resolvePromise({ status, stdout, stderr }));
  });
}

const deviationLines = stdout => stdout.split('\n').filter(line => line.startsWith('Abweichung: '));

async function withReplay(t) {
  const replay = await startReplay();
  t.after(() => replay.close());
  return replay;
}

function tempDir(t) {
  const dir = mkdtempSync(join(tmpdir(), 'openspider-ai-catalog-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

// ---------------------------------------------------------------------------------------------------------------
// Fixture und Aufnahme

// spec: AI-025 [M4]
test('Fixture: Aufnahme des ai-mock enthält alle Standardmodelle der Test-Fixture und die Abschaltdaten 30/200/null', () => {
  assert.notEqual(parseDay(today), null, 'meta.json: recorded_on');
  const anthropic = new Map(recordedList('anthropic').data.map(m => [m.id, m.retires_at]));
  const openrouter = new Map(recordedList('openrouter').data.map(m => [m.id, m.expiration_date]));
  const day = parseDay(today);
  assert.equal(anthropic.get('mock-claude'), null);
  assert.equal(parseDay(anthropic.get('mock-claude-b').slice(0, 10)) - day, 30);
  assert.equal(parseDay(anthropic.get('mock-claude-c').slice(0, 10)) - day, 200);
  assert.equal(parseDay(openrouter.get('mock/global-a')) - day, 30);
  assert.equal(parseDay(openrouter.get('mock/global-b')) - day, 200);
  assert.equal(openrouter.get('mock/global-c'), null);
  const ids = { anthropic: [...anthropic.keys()], openai: recordedList('openai').data.map(m => m.id), openrouter: [...openrouter.keys()] };
  for (const ref of defaultModelRefs(readJson(DEFAULTS))) assert.ok(ids[ref.provider].includes(ref.model), `${ref.provider}/${ref.model}`);
});

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 1: fehlendes Standardmodell → genau diese Abweichung; alles vorhanden → keine, kein Issue

// spec: AI-025 [M4]
test('Check gegen ai-mock: alle Standardmodelle vorhanden → keine Abweichung, kein Issue; je Anbieter ein Request', async t => {
  const replay = await withReplay(t);
  const out = join(tempDir(t), 'issue.json');
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING, '--issue-out', out], { ...KEYS, ...replay.env });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(deviationLines(result.stdout), []);
  assert.match(result.stdout, /Keine Abweichung \(Prüftag \d{4}-\d{2}-\d{2}\); kein Issue\./);
  assert.doesNotMatch(result.stdout, /würde öffnen/);
  assert.equal(existsSync(out), false, 'kein Issue');
  assert.deepEqual(replay.log.map(r => r.path).sort(), ['/anthropic/v1/models', '/openai/v1/models', '/openrouter/api/v1/models']);
  // Schlüssel nur als Kopfzeile des jeweiligen Anbieters, nie in der Ausgabe.
  assert.equal(replay.log.find(r => r.path.startsWith('/anthropic')).headers['x-api-key'], '[REDACTED]');
  assert.equal(replay.log.find(r => r.path.startsWith('/openai')).headers.authorization, '[REDACTED]');
  assert.doesNotMatch(result.stdout + result.stderr, /fixture-key/);
});

// spec: AI-025 [M4]
test('Check gegen ai-mock: fehlt ein Standardmodell in der Modellliste seines Anbieters, meldet der Lauf genau diese Abweichung', async t => {
  const replay = await withReplay(t);
  const list = recordedList('anthropic');
  list.data = list.data.filter(m => m.id !== 'mock-claude');
  replay.setModels('anthropic', list);
  const out = join(tempDir(t), 'issue.json');
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING, '--issue-out', out], { ...KEYS, ...replay.env });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(deviationLines(result.stdout), ['Abweichung: anthropic | mock-claude | messages | Modell fehlt | alt: in der Modellliste | neu: fehlt']);
  // Würde öffnen: ein Issue mit Anbieter, Modell, Endpunkt und Art der Abweichung.
  const issue = readJson(out);
  assert.equal(issue.title, `KI-Katalog-Check ${today}: 1 Abweichung bei Standardmodellen und Preisen (AI-025)`);
  assert.match(result.stdout, new RegExp(`^würde öffnen: ${issue.title.replace(/[()]/g, '\\$&')}$`, 'm'));
  assert.match(issue.body, /^\| Anbieter \| Modell \| Endpunkt \| Art der Abweichung \| alter Wert \| neuer Wert \|$/m);
  const rows = issue.body.split('\n').filter(line => /^\| (anthropic|openai|openrouter) /.test(line));
  assert.deepEqual(rows, ['| anthropic | mock-claude | messages | Modell fehlt | in der Modellliste | fehlt |']);
  assert.match(issue.body, /Geprüfte Modelllisten: openai, anthropic, openrouter\./);
});

// spec: AI-025 [M4]
test('Check gegen ai-mock: ein Standardmodell mit zwei Endpunkten fehlt → je Endpunkt eine Abweichung', async t => {
  const replay = await withReplay(t);
  replay.setModels('openai', { object: 'list', data: recordedList('openai').data.filter(m => m.id !== 'gpt-6-luna') });
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING], { ...KEYS, ...replay.env });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(deviationLines(result.stdout), [
    'Abweichung: openai | gpt-6-luna | decisions | Modell fehlt | alt: in der Modellliste | neu: fehlt',
    'Abweichung: openai | gpt-6-luna | responses | Modell fehlt | alt: in der Modellliste | neu: fehlt',
  ]);
});

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 2: abweichender OpenRouter-Preis mit altem und neuem Wert

// spec: AI-025 [M4]
test('Check gegen ai-mock: weicht der Preis eines OpenRouter-Mock-Modells von der Tabelle ab, erscheint die Abweichung mit altem und neuem Wert', async t => {
  const replay = await withReplay(t);
  const list = recordedList('openrouter');
  const model = list.data.find(m => m.id === 'mock/text');
  model.pricing.prompt = '0.000002';
  model.pricing.request = '0.0005';
  replay.setModels('openrouter', list);
  const out = join(tempDir(t), 'issue.json');
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING, '--issue-out', out], { ...KEYS, ...replay.env });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(deviationLines(result.stdout), [
    'Abweichung: openrouter | mock/text | chat-completions | Preis weicht ab (input_per_million) | alt: 1 | neu: 2',
    'Abweichung: openrouter | mock/text | chat-completions | Preis weicht ab (per_request) | alt: 0 | neu: 0.0005',
  ]);
  const issue = readJson(out);
  assert.match(issue.title, /: 2 Abweichungen bei/);
  assert.match(issue.body, /^\| openrouter \| mock\/text \| chat-completions \| Preis weicht ab \(input_per_million\) \| 1 \| 2 \|$/m);
  assert.match(issue.body, /nur dort abgeglichen, wo der Anbieter sie maschinenlesbar angibt \(OpenRouter\)/);
});

// spec: AI-025 [M4]
test('Preise: Anbieter ohne maschinenlesbare Preise (Anthropic, OpenAI) werden nur auf Existenz geprüft (K4-21 offen)', () => {
  const lists = new Map([['anthropic', normalizeModelList('anthropic', recordedList('anthropic'))]]);
  const prices = [{ provider: 'anthropic', model: 'mock-claude', endpoint: 'messages', input_per_million: 999, output_per_million: 999 }];
  assert.deepEqual(compareCatalog({ refs: [], prices, lists, today: parseDay(today) }), []);
  assert.equal(PROVIDERS.anthropic.prices, false);
  assert.equal(PROVIDERS.openai.prices, false);
  assert.equal(PROVIDERS.openrouter.prices, true);
});

// spec: AI-025 [M4]
test('Preise: OpenRouter-Zeichenketten je Token werden exakt auf USD je 1 Mio. Tokens umgerechnet (keine Scheinabweichung)', () => {
  const list = normalizeModelList('openrouter', { data: [{ id: 'x/y', pricing: { prompt: '0.0000003', completion: '0.0000025', input_cache_read: '0.00000003' } }] });
  const entry = { provider: 'openrouter', model: 'x/y', endpoint: 'chat-completions', input_per_million: 0.3, output_per_million: 2.5, cache_read_per_million: 0.03 };
  assert.deepEqual(compareCatalog({ refs: [], prices: [entry], lists: new Map([['openrouter', list]]), today: 0 }), []);
  // Tabelleneintrag eines OpenRouter-Modells, das in der Liste fehlt: Abweichung „Modell fehlt“.
  const gone = compareCatalog({ refs: [], prices: [{ ...entry, model: 'x/gone' }], lists: new Map([['openrouter', list]]), today: 0 });
  assert.deepEqual(gone.map(d => d.kind), ['Modell fehlt']);
});

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 3: ohne Secrets erfolgreich mit Hinweis, 0 Requests im Mock-Log

// spec: AI-025 [M4]
test('Check gegen ai-mock: ohne gesetzte Secrets endet der Lauf erfolgreich mit Hinweis; das Mock-Log zählt 0 Requests', async t => {
  const replay = await withReplay(t);
  const out = join(tempDir(t), 'issue.json');
  // Auch leere Werte (so reicht GitHub Actions ein nicht angelegtes Secret durch) gelten als nicht gesetzt.
  const empty = { AI_CATALOG_ANTHROPIC_API_KEY: '', AI_CATALOG_OPENAI_API_KEY: '', AI_CATALOG_OPENROUTER_API_KEY: '' };
  for (const env of [replay.env, { ...replay.env, ...empty }]) {
    const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING, '--issue-out', out], env);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /^Hinweis: Keine Secrets für den KI-Katalog-Check gesetzt \(AI_CATALOG_ANTHROPIC_API_KEY, AI_CATALOG_OPENAI_API_KEY, AI_CATALOG_OPENROUTER_API_KEY\); Prüfung übersprungen, kein Request gesendet\.$/m);
    assert.equal(existsSync(out), false);
  }
  const log = await (await fetch(`${replay.base}/__mock/log`)).json();
  assert.equal(log.length, 0);
});

// spec: AI-025 [M4]
test('Check: ohne Secrets in GitHub Actions Hinweis als Notice, Ausgabe deviations=0, kein Issue-Text', async t => {
  const replay = await withReplay(t);
  const output = join(tempDir(t), 'output');
  writeFileSync(output, '');
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING], { ...replay.env, GITHUB_ACTIONS: 'true', GITHUB_OUTPUT: output });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /^::notice title=KI-Katalog-Check::Hinweis: Keine Secrets/m);
  assert.equal(readFileSync(output, 'utf8'), 'deviations=0\n');
  assert.equal(replay.log.length, 0);
});

// spec: AI-025 [M4]
test('Check gegen ai-mock: nur ein Secret gesetzt → nur dieser Anbieter wird angefragt, die übrigen als nicht geprüft genannt', async t => {
  const replay = await withReplay(t);
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING], { AI_CATALOG_OPENROUTER_API_KEY: 'fixture-key', ...replay.env });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(replay.log.map(r => r.path), ['/openrouter/api/v1/models']);
  assert.match(result.stdout, /^Nicht geprüft: openai \(Secret AI_CATALOG_OPENAI_API_KEY nicht gesetzt\)$/m);
  assert.match(result.stdout, /^Nicht geprüft: anthropic \(Secret AI_CATALOG_ANTHROPIC_API_KEY nicht gesetzt\)$/m);
});

// ---------------------------------------------------------------------------------------------------------------
// Nachtrag 24.11.2026 (Q00, N4): Abschaltdaten

// spec: AI-025 [M4]
test('Check gegen ai-mock: retires_at (Anthropic) bzw. expiration_date (OpenRouter) in 30 Tagen → Abweichung mit Datum; 200 Tage oder null → keine', async t => {
  const replay = await withReplay(t);
  const defaults = readJson(DEFAULTS);
  defaults.tasks.decision.fallback.push({ provider: 'anthropic', model: 'mock-claude-b', endpoint: 'messages' });
  defaults.tasks['ask-sql'].fallback.push({ provider: 'openrouter', model: 'mock/global-a', endpoint: 'chat-completions' });
  const file = join(tempDir(t), 'defaults.json');
  writeFileSync(file, JSON.stringify(defaults));
  const result = await runCli(['--defaults', file, '--pricing', PRICING], { ...KEYS, ...replay.env });
  assert.equal(result.status, 0, result.stderr);
  const in30 = new Date((parseDay(today) + 30) * 86_400_000).toISOString().slice(0, 10);
  assert.deepEqual(deviationLines(result.stdout), [
    `Abweichung: anthropic | mock-claude-b | messages | Modell läuft aus am ${in30} | alt: – | neu: ${in30}`,
    `Abweichung: openrouter | mock/global-a | chat-completions | Modell läuft aus am ${in30} | alt: – | neu: ${in30}`,
  ]);
});

// spec: AI-025 [M4]
test('Abschaltdaten: Grenze 120 Tage (120 → Abweichung, 121 → keine), vergangenes Datum zählt, OpenAI shutdown_date als Datum oder Unix-Zeit', () => {
  const day = parseDay('2026-12-02');
  const at = offset => new Date((day + offset) * 86_400_000).toISOString().slice(0, 10);
  const list = normalizeModelList('openai', { data: [
    { id: 'm120', shutdown_date: at(120) },
    { id: 'm121', shutdown_date: at(121) },
    { id: 'past', shutdown_date: at(-3) },
    { id: 'unix', shutdown_date: (day + 10) * 86_400 },
    { id: 'none', shutdown_date: null },
  ] });
  const refs = ['m120', 'm121', 'past', 'unix', 'none'].map(model => ({ provider: 'openai', model, endpoint: 'responses' }));
  const kinds = compareCatalog({ refs, lists: new Map([['openai', list]]), today: day }).map(d => `${d.model}: ${d.kind}`);
  assert.deepEqual(kinds, [`m120: Modell läuft aus am ${at(120)}`, `past: Modell läuft aus am ${at(-3)}`, `unix: Modell läuft aus am ${at(10)}`]);
  assert.equal(expiryDay('2027-01-01T00:00:00Z'), '2027-01-01');
  assert.equal(expiryDay('kein Datum'), null);
});

// ---------------------------------------------------------------------------------------------------------------
// Ausgabe, Abruf, Absicherung

// spec: AI-025 [M4]
test('Ausgabe für den Issue-Job: deviations, issue_title und mehrzeiliger issue_body im GITHUB_OUTPUT-Format', async t => {
  const replay = await withReplay(t);
  const list = recordedList('anthropic');
  list.data = list.data.filter(m => m.id !== 'mock-claude-c');
  replay.setModels('anthropic', list);
  const output = join(tempDir(t), 'output');
  writeFileSync(output, '');
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING], { ...KEYS, ...replay.env, GITHUB_OUTPUT: output, GITHUB_SERVER_URL: 'https://github.example', GITHUB_REPOSITORY: 'owner/repo', GITHUB_RUN_ID: '42' });
  assert.equal(result.status, 0, result.stderr);
  const text = readFileSync(output, 'utf8');
  assert.match(text, /^deviations=1$/m);
  assert.match(text, new RegExp(`^issue_title=KI-Katalog-Check ${today}: 1 Abweichung bei Standardmodellen und Preisen \\(AI-025\\)$`, 'm'));
  const body = /^issue_body<<(EOF_[0-9a-f-]+)\n([\s\S]*)\n\1\n$/m.exec(text);
  assert.ok(body, text);
  assert.match(body[2], /\| anthropic \| mock-claude-c \| messages \| Modell fehlt \|/);
  assert.match(body[2], /Lauf: https:\/\/github\.example\/owner\/repo\/actions\/runs\/42/);
});

// spec: AI-025 [M4]
test('Issue-Text: Werte aus der Modellliste können die Tabelle nicht aufbrechen (| und Zeilenumbruch maskiert)', () => {
  const { body } = issueText({ deviations: [{ provider: 'openrouter', model: 'a|b\nc', endpoint: 'chat-completions', kind: 'Modell fehlt', old: 'x', new: 'y' }], today: parseDay('2026-12-02') });
  assert.match(body, /^\| openrouter \| a\\\|b c \| chat-completions \| Modell fehlt \| x \| y \|$/m);
});

// spec: AI-025 [M4]
test('Abruf: Anthropic-Modellliste seitenweise (has_more/last_id), Kopfzeilen je Anbieter', async () => {
  const calls = [];
  const pages = [{ data: [{ id: 'a' }], has_more: true, last_id: 'a' }, { data: [{ id: 'b', retires_at: '2027-01-01T00:00:00Z' }], has_more: false, last_id: 'b' }];
  const fetchImpl = async (url, init) => {
    calls.push({ url: String(url), headers: init.headers });
    return { ok: true, status: 200, json: async () => pages[calls.length - 1] };
  };
  const list = await fetchModelList('anthropic', { key: 'k', env: { AI_CATALOG_BASE_URL_ANTHROPIC: 'http://127.0.0.1:9/anthropic/v1' }, fetchImpl });
  assert.deepEqual([...list.keys()], ['a', 'b']);
  assert.equal(list.get('b').expires, '2027-01-01');
  assert.deepEqual(calls.map(c => c.url), ['http://127.0.0.1:9/anthropic/v1/models?limit=1000', 'http://127.0.0.1:9/anthropic/v1/models?limit=1000&after_id=a']);
  assert.equal(calls[0].headers['x-api-key'], 'k');
  assert.equal(calls[0].headers['anthropic-version'], '2023-06-01');
});

// spec: AI-025 [M4]
test('Abruf (K08-N1): HTTP-Fehler, Timeout und Verbindungsfehler nennen Anbieter, Endpunkt ohne Abfrageparameter und Art des Fehlers', async () => {
  const env = { AI_CATALOG_BASE_URL_ANTHROPIC: 'http://127.0.0.1:9/anthropic/v1' };
  const fails = async fetchImpl => {
    try {
      await fetchModelList('anthropic', { key: 'k', env, fetchImpl });
    } catch (error) {
      return error;
    }
    assert.fail('kein Fehler');
  };
  const timeout = Object.assign(new Error('The operation was aborted due to timeout'), { name: 'TimeoutError' });
  const refused = Object.assign(new TypeError('fetch failed'), { cause: Object.assign(new Error('connect ECONNREFUSED'), { code: 'ECONNREFUSED' }) });
  const unknownHost = Object.assign(new TypeError('fetch failed'), { cause: { code: 'ENOTFOUND' } });
  const reset = Object.assign(new TypeError('fetch failed'), { cause: { code: 'ECONNRESET' } });
  const cases = [
    [async () => ({ ok: false, status: 401, json: async () => ({}) }), 'HTTP 401'],
    [async () => { throw timeout; }, 'Timeout (keine Antwort binnen 30 s)'],
    [async () => { throw refused; }, 'Verbindung abgelehnt'],
    [async () => { throw unknownHost; }, 'Host nicht gefunden (ENOTFOUND)'],
    [async () => { throw reset; }, 'Verbindungsfehler (ECONNRESET)'],
    [async () => ({ ok: true, status: 200, json: async () => JSON.parse('{kaputt') }), 'Antwort ist kein JSON'],
  ];
  for (const [fetchImpl, reason] of cases) {
    const error = await fails(fetchImpl);
    assert.ok(error instanceof ProviderError, reason);
    assert.equal(error.message, `anthropic: Modellliste http://127.0.0.1:9/anthropic/v1/models – ${reason}`);
    assert.equal(error.endpoint, 'http://127.0.0.1:9/anthropic/v1/models', 'ohne ?limit/after_id');
    assert.doesNotMatch(error.message, /\bk\b|limit=/);
  }
});

// spec: AI-025 [M4]
test('K08-N1: ein gestörter Anbieter bricht die übrigen nicht ab – deren Abweichungen und Issue kommen, dann Exit 1', async t => {
  const replay = await withReplay(t);
  replay.setStatus('openai', 500);
  const list = recordedList('anthropic');
  list.data = list.data.filter(m => m.id !== 'mock-claude');
  replay.setModels('anthropic', list);
  const dir = tempDir(t);
  const out = join(dir, 'issue.json');
  const output = join(dir, 'output');
  writeFileSync(output, '');
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING, '--issue-out', out], { ...KEYS, ...replay.env, GITHUB_ACTIONS: 'true', GITHUB_OUTPUT: output });
  assert.equal(result.status, 1, 'rot in Actions');
  // Alle drei Anbieter wurden gefragt, die Prüfung lief nach dem Fehler weiter.
  assert.deepEqual(replay.log.map(r => r.path), ['/openai/v1/models', '/anthropic/v1/models', '/openrouter/api/v1/models']);
  const endpoint = `${replay.env.AI_CATALOG_BASE_URL_OPENAI}/models`;
  assert.match(result.stderr, new RegExp(`^Fehler: openai: Modellliste ${endpoint.replace(/[.]/g, '\\.')} – HTTP 500$`, 'm'));
  assert.match(result.stdout, new RegExp(`^Nicht geprüft: openai \\(HTTP 500: ${endpoint.replace(/[.]/g, '\\.')}\\)$`, 'm'));
  assert.match(result.stdout, /^::error title=KI-Katalog-Check::openai: Modellliste .* – HTTP 500$/m);
  // Abweichungen der übrigen Anbieter wie gewohnt, kein „Modell fehlt“ für die Modelle des gestörten Anbieters.
  assert.deepEqual(deviationLines(result.stdout), ['Abweichung: anthropic | mock-claude | messages | Modell fehlt | alt: in der Modellliste | neu: fehlt']);
  // Issue übergeben (Datei und Job-Ausgaben), bevor der Lauf rot endet; es nennt den nicht geprüften Anbieter.
  const issue = readJson(out);
  assert.match(issue.body, /\| anthropic \| mock-claude \| messages \| Modell fehlt \|/);
  assert.match(issue.body, /Geprüfte Modelllisten: anthropic, openrouter\./);
  assert.match(issue.body, /Nicht geprüft: openai \(HTTP 500: /);
  const text = readFileSync(output, 'utf8');
  assert.match(text, /^deviations=1$/m);
  assert.match(text, /^issue_title=KI-Katalog-Check /m);
  assert.ok(result.stdout.indexOf('würde öffnen:') < result.stdout.indexOf('::error title=KI-Katalog-Check::'), 'Fehler erst nach der Ausgabe des Issues');
  assert.doesNotMatch(result.stdout + result.stderr + text, /fixture-key/);
});

// spec: AI-025 [M4]
test('K08-N1: nicht erreichbarer Anbieter allein (Verbindung abgelehnt, keine Abweichung) → Exit 1, kein Issue, deviations=0', async t => {
  const replay = await withReplay(t);
  const probe = createServer();
  await new Promise(r => probe.listen(0, '127.0.0.1', r));
  const dead = `http://127.0.0.1:${probe.address().port}/openrouter/api/v1`;
  await new Promise(r => probe.close(r));
  const dir = tempDir(t);
  const out = join(dir, 'issue.json');
  const output = join(dir, 'output');
  writeFileSync(output, '');
  const result = await runCli(['--defaults', DEFAULTS, '--pricing', PRICING, '--issue-out', out], { ...KEYS, ...replay.env, AI_CATALOG_BASE_URL_OPENROUTER: dead, GITHUB_OUTPUT: output });
  assert.equal(result.status, 1);
  assert.match(result.stderr, new RegExp(`^Fehler: openrouter: Modellliste ${dead.replace(/[.]/g, '\\.')}/models – Verbindung abgelehnt$`, 'm'));
  assert.match(result.stdout, /^Nicht geprüft: openrouter \(Verbindung abgelehnt: /m);
  assert.deepEqual(deviationLines(result.stdout), [], 'kein „Modell fehlt“ für mock/text, mock/global-b, mock/global-c');
  assert.match(result.stdout, /Keine Abweichung \(Prüftag .*\); kein Issue\./);
  assert.equal(existsSync(out), false, 'kein Issue bei bloßer Störung');
  assert.equal(readFileSync(output, 'utf8'), 'deviations=0\n');
  assert.deepEqual(replay.log.map(r => r.path), ['/openai/v1/models', '/anthropic/v1/models']);
});

// spec: AI-025 [M4]
test('K08-N1: Fehler der Konfiguration (Basis-URL) bricht sofort ab, ohne Request', async () => {
  let calls = 0;
  await assert.rejects(
    runCheck({ defaults: readJson(DEFAULTS), pricing: readJson(PRICING), today: parseDay(today), env: { ...KEYS, AI_CATALOG_BASE_URL_OPENAI: 'http://example.com/v1' }, fetchImpl: async () => { calls += 1; }, log: () => {}, logError: () => {} }),
    /AI_CATALOG_BASE_URL_OPENAI: nur https oder Loopback/,
  );
  assert.equal(calls, 0);
});

// spec: AI-025 [M4]
test('Absicherung: Basis-URL-Überschreibung nur mit https oder auf Loopback; ohne Überschreibung die Anbieter-API', () => {
  assert.equal(baseUrl('openrouter', {}), 'https://openrouter.ai/api/v1');
  assert.equal(baseUrl('anthropic', {}), 'https://api.anthropic.com/v1');
  assert.equal(baseUrl('openai', {}), 'https://api.openai.com/v1');
  assert.equal(baseUrl('openai', { AI_CATALOG_BASE_URL_OPENAI: 'http://127.0.0.1:1234/openai/v1/' }), 'http://127.0.0.1:1234/openai/v1');
  assert.throws(() => baseUrl('openai', { AI_CATALOG_BASE_URL_OPENAI: 'http://example.com/v1' }), /nur https oder Loopback/);
});

// spec: AI-025 [M4]
test('Standardmodelle: Modell und Ersatzliste je Aufgabe, je Tripel einmal; model null zählt nicht', () => {
  const refs = defaultModelRefs({ tasks: {
    a: { model: { provider: 'openai', model: 'm', endpoint: 'responses' }, fallback: [{ provider: 'anthropic', model: 'c', endpoint: 'messages' }] },
    b: { model: null, fallback: [{ provider: 'openai', model: 'm', endpoint: 'responses' }] },
  } });
  assert.deepEqual(refs.map(r => [r.provider, r.model, r.endpoint, r.where]), [
    ['openai', 'm', 'responses', ['tasks.a.model', 'tasks.b.fallback[0]']],
    ['anthropic', 'c', 'messages', ['tasks.a.fallback[0]']],
  ]);
  // Die ausgelieferte task-defaults.json: OpenRouter-Ersatz wird mit geprüft, Ollama kommt nicht vor.
  const shipped = defaultModelRefs(readJson(join(root, 'resources/ai/task-defaults.json')));
  assert.ok(shipped.some(r => r.provider === 'openrouter'));
  assert.ok(shipped.every(r => PROVIDERS[r.provider]), 'jeder Anbieter der Standardmodelle hat einen Modelllisten-Abgleich');
});

// ---------------------------------------------------------------------------------------------------------------
// Workflow .github/workflows/ai-catalog-check.yml

// spec: AI-025 [M4]
test('Workflow: wöchentlich geplant plus workflow_dispatch, Rechte minimal, Secrets nur im Check-Job, Issue nur im eigenen Job', () => {
  const text = readFileSync(join(root, '.github/workflows/ai-catalog-check.yml'), 'utf8');
  const job = name => `\n${text.split(`\n  ${name}:\n`)[1].split(/\n  [a-z-]+:\n/)[0]}`;
  assert.match(text, /\n  schedule:\n    - cron: '\d+ \d+ \* \* [0-6]'\n  workflow_dispatch:\n/);
  assert.match(text, /\npermissions:\n  contents: read\n/);
  // Nur der Job `issue` darf Issues schreiben; er bekommt keine Anbieter-Secrets und checkt nichts aus.
  assert.equal(text.match(/issues: write/g).length, 1);
  assert.match(job('issue'), /\n    needs: check\n/);
  // K08-N1: Issue auch bei rotem Check-Job (Anbieter gestört), aber nur mit Abweichungen und nicht nach Abbruch.
  assert.match(job('issue'), /\n    if: \$\{\{ !cancelled\(\) && needs\.check\.outputs\.deviations != '' && needs\.check\.outputs\.deviations != '0' \}\}\n/);
  assert.match(job('issue'), /\n    permissions:\n      issues: write\n/);
  assert.doesNotMatch(job('issue'), /secrets\.|actions\/checkout/);
  assert.match(job('issue'), /run: gh issue create --title "\$ISSUE_TITLE" --body "\$ISSUE_BODY"/);
  // Anbieter-Secrets nur im geplanten/manuellen Check-Job, nie für Push/Pull Request.
  assert.match(job('check'), /\n    if: github\.event_name == 'schedule' \|\| github\.event_name == 'workflow_dispatch'\n/);
  for (const name of Object.values(PROVIDERS).map(p => p.secret)) {
    assert.match(job('check'), new RegExp(`\\n          ${name}: \\$\\{\\{ secrets\\.${name} \\}\\}\\n`), name);
  }
  assert.equal(text.match(/secrets\./g).length, 3);
  assert.doesNotMatch(job('tests'), /secrets\./);
  assert.match(job('check'), /run: node scripts\/ai\/catalog-check\.mjs\n/);
  // Aktionen mit festem Commit-SHA.
  for (const uses of text.match(/uses: \S+/g)) assert.match(uses, /@[0-9a-f]{40}$/, uses);
});

// spec: INTEG-161
// `fetch` nimmt bei einem fremden Host nur `authorization` und Cookies weg, nicht `x-api-key`: Der Abgleich folgt deshalb
// keiner Weiterleitung.
test('eine Weiterleitung wird nicht verfolgt: der zweite Server erhält keine Anfrage', async t => {
  const listen = async handler => {
    const server = createServer(handler);
    await new Promise(done => server.listen(0, '127.0.0.1', done));
    t.after(() => server.close());
    return `http://127.0.0.1:${server.address().port}`;
  };
  let stolen = 0;
  const target = await listen((_, res) => { stolen += 1; res.end('{"data":[]}'); });
  let status = 301;
  const source = await listen((_, res) => { res.writeHead(status, { location: `${target}/v1/models` }); res.end(); });
  for (status of [301, 302, 307, 308]) {
    for (const provider of Object.keys(PROVIDERS)) {
      await assert.rejects(
        fetchModelList(provider, { key: 'sk-TEST-REDIRECT', env: { [PROVIDERS[provider].baseEnv]: `${source}/v1` } }),
        error => error instanceof ProviderError && error.message.includes(`HTTP ${status}`) && !error.message.includes('sk-TEST-REDIRECT'),
      );
    }
  }
  assert.equal(stolen, 0);
});
