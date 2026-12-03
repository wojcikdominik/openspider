// Unabhängige Abnahme M4-K08, Teil wöchentlicher CI-Check (08 AI-025, Beschreibung Punkt 1, Kriterien „Check gegen
// ai-mock …“, „Ohne gesetzte Secrets …“ und Nachtrag 24.11.2026 zu Abschaltdaten). Geschrieben allein aus der Spec.
// Geprüft wird `scripts/ai/catalog-check.mjs` als Kommandozeile (so wie der Workflow sie aufruft) gegen einen eigenen
// kleinen HTTP-Server auf 127.0.0.1 (zufälliger Port), der die Modelllisten der drei Anbieter in der Form liefert, die die
// Adapter (`crates/os-ai/src/adapters/*`) und der ai-mock (`crates/os-testsite/src/mocks/ai`) verwenden: Anthropic
// `GET /v1/models` (`data[]`, `has_more`, `last_id`, `retires_at`), OpenAI `GET /v1/models` (`data[]`, `shutdown_date`),
// OpenRouter `GET /api/v1/models` (`data[]`, `pricing` in USD je Token als Zeichenkette, `expiration_date`).
// Basis-URLs über die dokumentierten Variablen `AI_CATALOG_BASE_URL_<ANBIETER>`, Secrets über die im Skript bzw. Workflow
// dokumentierten Namen. Kein echter Anbieter, keine echten Schlüssel. Dazu statische Prüfung des Workflows.
import { test, before, after, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { execFile, spawnSync } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const script = join(root, 'scripts/ai/catalog-check.mjs');
const fx = name => join(root, 'tests/fixtures/ai/k08-acceptance', name);
const readFx = name => JSON.parse(readFileSync(fx(name), 'utf8'));

// Erfundene Testschlüssel (keine echten Schlüssel); jeder ist in der Ausgabe eindeutig erkennbar.
const KEYS = {
  anthropic: 'sk-ant-ACCK08-fake-0a1b2c3d4e5f-anthropic',
  openai: 'sk-ACCK08-fake-9f8e7d6c5b4a-openai',
  openrouter: 'sk-or-ACCK08-fake-1122334455-openrouter',
};
const SECRET = { anthropic: 'AI_CATALOG_ANTHROPIC_API_KEY', openai: 'AI_CATALOG_OPENAI_API_KEY', openrouter: 'AI_CATALOG_OPENROUTER_API_KEY' };
const TODAY = '2027-01-05';

// ---------------------------------------------------------------------------------------------------------------------
// Lokaler Server

const state = { requests: [], lists: {}, status: {}, hang: {}, pages: null };
let server;
let port;

function resetState() {
  state.requests = [];
  state.lists = { anthropic: readFx('models-anthropic.json'), openai: readFx('models-openai.json'), openrouter: readFx('models-openrouter.json') };
  state.status = {};
  state.hang = {};
  state.pages = null;
}

before(async () => {
  server = createServer((req, res) => {
    const url = new URL(req.url, 'http://127.0.0.1');
    state.requests.push({ method: req.method, path: url.pathname, query: Object.fromEntries(url.searchParams), headers: req.headers });
    const route = { '/anthropic/v1/models': 'anthropic', '/openai/v1/models': 'openai', '/openrouter/api/v1/models': 'openrouter' }[url.pathname];
    if (!route) {
      res.writeHead(404, { 'content-type': 'application/json' });
      res.end('{"error":{"message":"not found"}}');
      return;
    }
    if (state.hang[route]) return; // antwortet nie
    const status = state.status[route];
    if (status) {
      res.writeHead(status, { 'content-type': 'application/json' });
      // Manche Anbieter wiederholen Teile des Schlüssels im Fehlertext; die Meldung des Checks darf ihn trotzdem nie zeigen.
      const auth = req.headers['x-api-key'] ?? req.headers.authorization ?? '';
      res.end(JSON.stringify({ error: { type: 'error', message: `status ${status} for key ${auth}` } }));
      return;
    }
    let body = state.lists[route];
    if (route === 'anthropic' && state.pages) {
      body = url.searchParams.get('after_id') === state.pages[0].last_id ? state.pages[1] : state.pages[0];
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify(body));
  });
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  port = server.address().port;
});

after(async () => {
  server.closeAllConnections?.();
  await new Promise(r => server.close(r));
});

beforeEach(() => resetState());

const base = provider => `http://127.0.0.1:${port}${{ anthropic: '/anthropic/v1', openai: '/openai/v1', openrouter: '/openrouter/api/v1' }[provider]}`;

function cleanEnv() {
  const env = { ...process.env };
  for (const k of Object.keys(env)) if (k.startsWith('AI_CATALOG') || k.startsWith('GITHUB_') || k.startsWith('AI_DATA_AGE')) delete env[k];
  return env;
}

/** Startet den Check (asynchron, damit der Server im selben Prozess antworten kann). */
function check({ keys = ['anthropic', 'openai', 'openrouter'], today = TODAY, defaults = fx('catalog-defaults.json'), pricing = fx('catalog-pricing.json'), github = false, timeout = 90_000 } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'acc-k08-cat-'));
  const issueOut = join(dir, 'issue.json');
  const env = { ...cleanEnv(), TZ: 'UTC' };
  for (const p of ['anthropic', 'openai', 'openrouter']) env[`AI_CATALOG_BASE_URL_${p.toUpperCase()}`] = base(p);
  for (const p of keys) env[SECRET[p]] = KEYS[p];
  if (github) {
    env.GITHUB_ACTIONS = 'true';
    env.GITHUB_OUTPUT = join(dir, 'output.txt');
    env.GITHUB_STEP_SUMMARY = join(dir, 'summary.md');
  }
  const args = [script, '--today', today, '--defaults', defaults, '--pricing', pricing, '--issue-out', issueOut];
  return new Promise(resolvePromise => {
    execFile(process.execPath, args, { cwd: root, env, timeout, encoding: 'utf8' }, (error, stdout, stderr) => {
      const read = p => (existsSync(p) ? readFileSync(p, 'utf8') : '');
      const result = {
        code: error ? (typeof error.code === 'number' ? error.code : -1) : 0,
        killed: Boolean(error?.killed),
        out: stdout,
        err: stderr,
        issue: read(issueOut),
        output: github ? read(env.GITHUB_OUTPUT) : '',
        summary: github ? read(env.GITHUB_STEP_SUMMARY) : '',
      };
      result.all = [result.out, result.err, result.issue, result.output, result.summary].join('\n');
      rmSync(dir, { recursive: true, force: true });
      resolvePromise(result);
    });
  });
}

const deviationLines = r => r.out.split('\n').filter(l => /^Abweichung/.test(l));
const requestsTo = provider => state.requests.filter(q => q.path.startsWith(`/${provider}/`));

function assertNoKey(r) {
  for (const key of Object.values(KEYS)) {
    assert.ok(!r.all.includes(key), `Schlüssel erscheint in der Ausgabe: ${key.slice(0, 8)}…`);
    // auch kein längerer Ausschnitt (≥ 12 Zeichen) des Schlüssels
    for (let i = 0; i + 12 <= key.length; i += 4) assert.ok(!r.all.includes(key.slice(i, i + 12)), 'Teil eines Schlüssels in der Ausgabe');
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// Abgleich der Modelle

test('alle Standardmodelle vorhanden → keine Abweichung und kein Issue', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const r = await check({ github: true });
  assert.equal(r.code, 0, r.all);
  assert.deepEqual(deviationLines(r), []);
  assert.equal(r.issue, '', 'keine Issue-Datei');
  assert.doesNotMatch(r.out, /würde öffnen/);
  assert.match(r.output, /^deviations=0$/m, 'Job-Ausgabe deviations=0 → der Issue-Job läuft nicht');
  assert.doesNotMatch(r.output, /issue_title/);
  // Je Anbieter genau die Modellliste abgefragt, mit dem Schlüssel in der Form des Anbieters.
  assert.equal(requestsTo('anthropic').length, 1);
  assert.equal(requestsTo('openai').length, 1);
  assert.equal(requestsTo('openrouter').length, 1);
  assert.equal(requestsTo('anthropic')[0].headers['x-api-key'], KEYS.anthropic);
  assert.ok(requestsTo('anthropic')[0].headers['anthropic-version'], 'anthropic-version gesetzt');
  assert.equal(requestsTo('openai')[0].headers.authorization, `Bearer ${KEYS.openai}`);
  assert.equal(requestsTo('openrouter')[0].headers.authorization, `Bearer ${KEYS.openrouter}`);
  assert.ok(state.requests.every(q => q.method === 'GET'), 'nur lesende Requests');
  assertNoKey(r);
});

test('ein Standardmodell fehlt in der Liste seines Anbieters → genau diese Abweichung mit Anbieter, Modell, Endpunkt', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  state.lists.anthropic = { ...state.lists.anthropic, data: state.lists.anthropic.data.filter(m => m.id !== 'acc-claude') };
  const r = await check({ github: true });
  assert.equal(r.code, 0, r.all);
  const lines = deviationLines(r);
  assert.equal(lines.length, 1, lines.join('\n'));
  assert.match(lines[0], /anthropic/);
  assert.match(lines[0], /acc-claude/);
  assert.match(lines[0], /messages/);
  assert.match(lines[0], /fehlt/i);
  assert.match(r.output, /^deviations=1$/m);
  const issue = JSON.parse(r.issue);
  assert.ok(issue.title && issue.body, 'Titel und Text des Issues');
  for (const s of ['anthropic', 'acc-claude', 'messages']) assert.ok(issue.body.includes(s), `Issue nennt ${s}`);
  assert.doesNotMatch(issue.body, /acc-luna|acc\/router/, 'nur die eine Abweichung');
  assert.match(r.output, /issue_title/);
  assertNoKey(r);
});

test('Modell nur unter einem anderen Endpunkt verwendet: fehlt es, nennt die Abweichung jeden Endpunkt der Verwendung', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // acc-luna ist Standardmodell über `decisions` und `responses` (zwei Tripel nach AI-010). Fehlt es in der Liste, ist das
  // je Tripel eine Abweichung (Ausgabe: „Anbieter, Modell, Endpunkt“).
  state.lists.openai = { ...state.lists.openai, data: state.lists.openai.data.filter(m => m.id !== 'acc-luna') };
  const r = await check();
  const lines = deviationLines(r);
  assert.equal(lines.length, 2, lines.join('\n'));
  assert.ok(lines.some(l => /openai/.test(l) && /acc-luna/.test(l) && /decisions/.test(l)));
  assert.ok(lines.some(l => /openai/.test(l) && /acc-luna/.test(l) && /responses/.test(l)));
});

test('Anthropic-Liste über zwei Seiten (has_more/last_id): Modell auf Seite 2 gilt als vorhanden', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const all = state.lists.anthropic.data;
  state.pages = [
    { data: [all[1]], has_more: true, first_id: all[1].id, last_id: all[1].id },
    { data: [all[0]], has_more: false, first_id: all[0].id, last_id: all[0].id },
  ];
  const r = await check({ keys: ['anthropic'] });
  assert.equal(r.code, 0, r.all);
  assert.deepEqual(deviationLines(r), []);
  assert.equal(requestsTo('anthropic').length, 2);
  assert.equal(requestsTo('anthropic')[1].query.after_id, all[1].id);
});

// ---------------------------------------------------------------------------------------------------------------------
// Preise (OpenRouter)

test('abweichender OpenRouter-Preis → Abweichung mit altem und neuem Wert', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  state.lists.openrouter = structuredClone(state.lists.openrouter);
  state.lists.openrouter.data[0].pricing.prompt = '0.0000025'; // 2,5 USD je 1 Mio. statt 1
  const r = await check({ github: true });
  const lines = deviationLines(r);
  assert.equal(lines.length, 1, lines.join('\n'));
  assert.match(lines[0], /openrouter/);
  assert.match(lines[0], /acc\/router/);
  assert.match(lines[0], /chat-completions/);
  assert.match(lines[0], /Preis/i);
  assert.match(lines[0], /\b1\b/, 'alter Wert 1');
  assert.match(lines[0], /2\.5|2,5/, 'neuer Wert 2,5');
  const issue = JSON.parse(r.issue);
  assert.match(issue.body, /2\.5|2,5/);
  assert.match(r.output, /^deviations=1$/m);
});

test('gleicher OpenRouter-Preis in anderer Schreibweise ("1e-6") → keine Abweichung', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  state.lists.openrouter = structuredClone(state.lists.openrouter);
  state.lists.openrouter.data[0].pricing.prompt = '1e-6';
  state.lists.openrouter.data[0].pricing.completion = '0.0000050';
  const r = await check({ keys: ['openrouter'] });
  assert.deepEqual(deviationLines(r), []);
});

test('Anthropic/OpenAI ohne maschinenlesbare Preise: nur Existenz geprüft, Preise der Tabelle lösen nichts aus', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // „Offen (Plan K4-21)“: bei diesen Anbietern nur Existenz der Modelle. Eine Modellliste mit fremden Preisfeldern darf
  // keine Preisabweichung erzeugen.
  state.lists.anthropic = structuredClone(state.lists.anthropic);
  state.lists.anthropic.data[0].pricing = { prompt: '0.9' };
  const r = await check({ keys: ['anthropic', 'openai'] });
  assert.deepEqual(deviationLines(r), []);
});

// ---------------------------------------------------------------------------------------------------------------------
// Abschaltdaten (Nachtrag 24.11.2026)

test('Anthropic retires_at in 30 Tagen → Abweichung mit Datum; in 200 Tagen oder null → keine', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  state.lists.anthropic = structuredClone(state.lists.anthropic);
  state.lists.anthropic.data[0].retires_at = '2027-02-04T00:00:00Z'; // TODAY + 30
  let r = await check({ keys: ['anthropic'] });
  let lines = deviationLines(r);
  assert.equal(lines.length, 1, lines.join('\n'));
  assert.match(lines[0], /anthropic/);
  assert.match(lines[0], /acc-claude/);
  assert.match(lines[0], /2027-02-04/);
  assert.match(lines[0], /läuft aus/);

  resetState();
  state.lists.anthropic.data[0].retires_at = '2027-07-24T00:00:00Z'; // TODAY + 200
  r = await check({ keys: ['anthropic'] });
  assert.deepEqual(deviationLines(r), []);

  resetState(); // retires_at: null (Fixture)
  r = await check({ keys: ['anthropic'] });
  assert.deepEqual(deviationLines(r), []);
});

test('OpenRouter expiration_date in 30 Tagen → Abweichung mit Datum; in 200 Tagen oder null → keine', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  state.lists.openrouter = structuredClone(state.lists.openrouter);
  state.lists.openrouter.data[0].expiration_date = '2027-02-04';
  let r = await check({ keys: ['openrouter'] });
  let lines = deviationLines(r);
  assert.equal(lines.length, 1, lines.join('\n'));
  assert.match(lines[0], /openrouter/);
  assert.match(lines[0], /acc\/router/);
  assert.match(lines[0], /2027-02-04/);

  resetState();
  state.lists.openrouter.data[0].expiration_date = '2027-07-24';
  r = await check({ keys: ['openrouter'] });
  assert.deepEqual(deviationLines(r), []);
});

test('OpenAI shutdown_date in 30 Tagen → Abweichung (Datum als Text und als Unix-Zeit)', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // Die Spec nennt nur den Feldnamen `shutdown_date` (Beobachtung 24.11.2026), nicht sein Format; beide üblichen Formen.
  for (const value of ['2027-02-04', Date.UTC(2027, 1, 4) / 1000]) {
    resetState();
    state.lists.openai = structuredClone(state.lists.openai);
    state.lists.openai.data[0].shutdown_date = value;
    const r = await check({ keys: ['openai'] });
    const lines = deviationLines(r);
    assert.ok(lines.length >= 1, `shutdown_date ${value}: ${r.all}`);
    assert.ok(lines.every(l => /acc-luna/.test(l) && /2027-02-04/.test(l)), lines.join('\n'));
  }
});

test('Frist: Abschaltdatum genau 120 Tage nach dem Prüftag → Abweichung, 121 Tage → keine', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  state.lists.openrouter = structuredClone(state.lists.openrouter);
  state.lists.openrouter.data[0].expiration_date = '2027-05-05'; // TODAY + 120
  assert.equal(deviationLines(await check({ keys: ['openrouter'] })).length, 1);
  resetState();
  state.lists.openrouter = structuredClone(state.lists.openrouter);
  state.lists.openrouter.data[0].expiration_date = '2027-05-06'; // TODAY + 121
  assert.equal(deviationLines(await check({ keys: ['openrouter'] })).length, 0);
});

test('Abschaltdatum eines Nicht-Standardmodells → keine Abweichung', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  state.lists.openrouter = structuredClone(state.lists.openrouter);
  state.lists.openrouter.data[1].expiration_date = '2027-01-10';
  state.lists.anthropic = structuredClone(state.lists.anthropic);
  state.lists.anthropic.data[1].retires_at = '2027-01-10T00:00:00Z';
  const r = await check();
  assert.deepEqual(deviationLines(r), []);
});

// ---------------------------------------------------------------------------------------------------------------------
// Secrets

test('ohne Secrets: Exit 0 mit Hinweis, 0 Requests am Server, kein Issue', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const r = await check({ keys: [], github: true });
  assert.equal(r.code, 0, r.all);
  assert.match(r.out, /Hinweis|notice/i);
  assert.match(r.out, /Secret/i);
  assert.equal(state.requests.length, 0, 'kein Request');
  assert.equal(r.issue, '');
  assert.doesNotMatch(r.output, /issue_title/);
  assert.doesNotMatch(r.output, /^deviations=[1-9]/m);
});

test('ohne Secrets und mit leeren Secrets (wie in Actions bei nicht angelegten Repository-Secrets): 0 Requests', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // In GitHub Actions ergibt `${{ secrets.X }}` für ein nicht angelegtes Secret eine leere Zeichenkette.
  const dir = mkdtempSync(join(tmpdir(), 'acc-k08-cat-'));
  try {
    const env = { ...cleanEnv(), TZ: 'UTC', GITHUB_ACTIONS: 'true' };
    for (const p of ['anthropic', 'openai', 'openrouter']) {
      env[`AI_CATALOG_BASE_URL_${p.toUpperCase()}`] = base(p);
      env[SECRET[p]] = '';
    }
    const r = await new Promise(res =>
      execFile(process.execPath, [script, '--today', TODAY, '--defaults', fx('catalog-defaults.json'), '--pricing', fx('catalog-pricing.json')], { cwd: root, env, encoding: 'utf8', timeout: 60_000 }, (e, out, err) => res({ code: e ? e.code : 0, out, err })),
    );
    assert.equal(r.code, 0, `${r.out}\n${r.err}`);
    assert.equal(state.requests.length, 0);
    assert.match(r.out, /notice/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('ein Secret gesetzt, zwei nicht → nur dieser Anbieter wird gefragt', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  for (const only of ['anthropic', 'openai', 'openrouter']) {
    resetState();
    const r = await check({ keys: [only] });
    assert.equal(r.code, 0, r.all);
    const providers = [...new Set(state.requests.map(q => q.path.split('/')[1]))];
    assert.deepEqual(providers, [only], `nur ${only} gefragt`);
    assert.deepEqual(deviationLines(r), [], 'übersprungene Anbieter erzeugen kein „Modell fehlt“');
    assertNoKey(r);
  }
});

// ---------------------------------------------------------------------------------------------------------------------
// Fehler der Anbieter

for (const status of [401, 500]) {
  test(`Anbieter antwortet mit ${status} → klare Meldung (Anbieter, Status), kein falsches „Modell fehlt“, kein Schlüssel`, async () => {
    // spec: AI-025 [M4]
    // acceptance: independent
    state.status.openai = status;
    const r = await check({ github: true });
    assert.match(r.all, new RegExp(`openai[^\\n]*${status}|${status}[^\\n]*openai`, 'i'), `Meldung nennt Anbieter und Status:\n${r.all}`);
    assert.doesNotMatch(r.all, /acc-luna[^\n]*fehlt|Modell fehlt[^\n]*acc-luna/, 'kein „Modell fehlt“ für das Modell des gestörten Anbieters');
    assert.ok(!/issue_title/.test(r.output) || !/acc-luna/.test(r.output), 'kein Issue mit falschem „Modell fehlt“');
    assert.notEqual(r.code, 0, 'ein gestörter Anbieter ist kein grüner Lauf ohne Abweichung');
    assertNoKey(r);
  });
}

test('Anbieter antwortet nicht (Timeout) → klare Meldung mit Anbieter, kein „Modell fehlt“, kein Schlüssel', { timeout: 120_000 }, async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  // Der Check hat eine feste Frist je Request (kein Parameter); der Test wartet sie ab (Obergrenze 90 s).
  state.hang.anthropic = true;
  const r = await check({ github: true, timeout: 100_000 });
  assert.equal(r.killed, false, 'der Check endet von selbst (eigene Frist)');
  assert.notEqual(r.code, 0, r.all);
  assert.doesNotMatch(r.all, /Modell fehlt/);
  assertNoKey(r);
  assert.match(r.err, /anthropic/i, `Meldung nennt den Anbieter:\n${r.err}`);
});

test('Anbieter nicht erreichbar (Verbindung abgelehnt) → klare Meldung mit Anbieter', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const dir = mkdtempSync(join(tmpdir(), 'acc-k08-cat-'));
  try {
    // freier Port ohne Server
    const probe = createServer();
    await new Promise(r => probe.listen(0, '127.0.0.1', r));
    const dead = probe.address().port;
    await new Promise(r => probe.close(r));
    const env = { ...cleanEnv(), TZ: 'UTC', AI_CATALOG_BASE_URL_OPENROUTER: `http://127.0.0.1:${dead}/api/v1`, [SECRET.openrouter]: KEYS.openrouter };
    const r = await new Promise(res =>
      execFile(process.execPath, [script, '--today', TODAY, '--defaults', fx('catalog-defaults.json'), '--pricing', fx('catalog-pricing.json')], { cwd: root, env, encoding: 'utf8', timeout: 60_000 }, (e, out, err) => res({ code: e ? e.code : 0, out, err })),
    );
    assert.notEqual(r.code, 0);
    assert.doesNotMatch(`${r.out}${r.err}`, /Modell fehlt/);
    assert.ok(!`${r.out}${r.err}`.includes(KEYS.openrouter));
    assert.match(r.err, /openrouter/i, `Meldung nennt den Anbieter:\n${r.err}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('Schlüssel erscheint in keiner Ausgabe (stdout, stderr, Issue-Text, Job-Ausgaben) – auch bei Abweichungen', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  state.lists.openai = { ...state.lists.openai, data: [] };
  state.lists.openrouter = structuredClone(state.lists.openrouter);
  state.lists.openrouter.data[0].pricing.completion = '0.00001';
  const r = await check({ github: true });
  assert.ok(deviationLines(r).length >= 2);
  assert.ok(r.issue.length > 0 && r.output.length > 0 && r.summary.length > 0);
  assertNoKey(r);
});

test('Basis-URL-Überschreibung nur für https oder Loopback (keine Umleitung der Schlüssel an fremde http-Hosts)', async () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const env = { ...cleanEnv(), AI_CATALOG_BASE_URL_OPENAI: 'http://example.invalid/v1', [SECRET.openai]: KEYS.openai };
  const r = await new Promise(res =>
    execFile(process.execPath, [script, '--today', TODAY, '--defaults', fx('catalog-defaults.json'), '--pricing', fx('catalog-pricing.json')], { cwd: root, env, encoding: 'utf8', timeout: 60_000 }, (e, out, err) => res({ code: e ? e.code : 0, out, err })),
  );
  assert.notEqual(r.code, 0);
  assert.ok(!`${r.out}${r.err}`.includes(KEYS.openai));
});

// ---------------------------------------------------------------------------------------------------------------------
// Workflow statisch

function yaml(file) {
  const r = spawnSync('ruby', ['-ryaml', '-rjson', '-e', 'puts JSON.generate(YAML.load_file(ARGV[0]))', file], { encoding: 'utf8' });
  assert.equal(r.status, 0, `ruby -ryaml: ${r.stderr}`);
  return JSON.parse(r.stdout);
}

const WF = join(root, '.github/workflows/ai-catalog-check.yml');

test('Workflow: Zeitplan und workflow_dispatch vorhanden; Check läuft im geplanten Lauf', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const wf = yaml(WF);
  const on = wf.on ?? wf.true; // Psych liest den Schlüssel `on` als true
  assert.ok(on, 'Auslöser vorhanden');
  assert.ok(Array.isArray(on.schedule) && on.schedule.length >= 1 && on.schedule.every(s => typeof s.cron === 'string'), 'schedule mit cron');
  const fields = on.schedule[0].cron.trim().split(/\s+/);
  assert.equal(fields.length, 5);
  assert.match(fields[4], /^[0-6]$|^(MON|TUE|WED|THU|FRI|SAT|SUN)$/i, 'wöchentlich (fester Wochentag)');
  assert.equal(fields[2], '*', 'jeder Tag des Monats (wöchentlich über den Wochentag)');
  assert.ok(Object.hasOwn(on, 'workflow_dispatch'), 'workflow_dispatch');
  const runsCheck = Object.values(wf.jobs).filter(j => (j.steps ?? []).some(s => /scripts\/ai\/catalog-check\.mjs/.test(s.run ?? '')));
  assert.equal(runsCheck.length, 1, 'genau ein Job ruft den Check');
  const cond = runsCheck[0].if ?? '';
  assert.ok(cond === '' || /schedule/.test(cond), `Check läuft beim Zeitplan (if: ${cond})`);
});

test('Workflow: Rechte minimal – issues: write nur im Issue-Job, dieser ohne Anbieter-Secrets', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const wf = yaml(WF);
  const text = readFileSync(WF, 'utf8');
  const top = wf.permissions;
  assert.ok(top && typeof top === 'object', 'Rechte auf Workflow-Ebene ausdrücklich gesetzt');
  assert.ok(Object.values(top).every(v => v === 'read' || v === 'none'), `Workflow-Ebene nur lesend: ${JSON.stringify(top)}`);
  const writers = Object.entries(wf.jobs).filter(([, j]) => j.permissions && Object.values(j.permissions).includes('write'));
  assert.equal(writers.length, 1, `genau ein Job mit Schreibrecht: ${writers.map(([id]) => id)}`);
  const [issueId, issueJob] = writers[0];
  assert.deepEqual(issueJob.permissions, { issues: 'write' }, 'Issue-Job: nur issues: write');
  const issueText = JSON.stringify(issueJob);
  assert.doesNotMatch(issueText, /secrets\.AI_CATALOG|AI_CATALOG_[A-Z]+_API_KEY/, 'Issue-Job ohne Anbieter-Secrets');
  assert.doesNotMatch(issueText, /secrets\.(?!GITHUB_TOKEN)/, 'Issue-Job ohne weitere Secrets');
  assert.ok(issueJob.needs, 'Issue-Job hängt am Check-Job');
  // Der Job mit Anbieter-Secrets hat kein Schreibrecht.
  for (const [id, job] of Object.entries(wf.jobs)) {
    if (/AI_CATALOG_[A-Z]+_API_KEY/.test(JSON.stringify(job))) {
      assert.notEqual(id, issueId);
      assert.ok(!job.permissions || Object.values(job.permissions).every(v => v !== 'write'), `Job ${id} mit Secrets ohne Schreibrecht`);
      assert.ok(!/actions\/upload-artifact/.test(JSON.stringify(job)), 'keine Artefakte aus dem Job mit Secrets');
    }
  }
  assert.doesNotMatch(text, /pull_request_target/, 'kein pull_request_target (Secrets für fremde Zweige)');
});

test('Workflow: Aktionen mit festem Commit-SHA', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const wf = yaml(WF);
  const uses = Object.values(wf.jobs).flatMap(j => [j.uses, ...(j.steps ?? []).map(s => s.uses)]).filter(Boolean);
  assert.ok(uses.length > 0);
  for (const u of uses) {
    if (u.startsWith('./')) continue;
    assert.match(u, /@[0-9a-f]{40}$/, `fester SHA: ${u}`);
  }
});

test('Workflow: kein Secret in run:-Zeilen, Secrets nur über env des Check-Schritts', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const wf = yaml(WF);
  for (const [id, job] of Object.entries(wf.jobs)) {
    for (const step of job.steps ?? []) {
      const run = step.run ?? '';
      assert.doesNotMatch(run, /\$\{\{\s*secrets\./, `Job ${id}: kein secrets.* direkt in run`);
      assert.doesNotMatch(run, /(echo|printf|cat|env\b|printenv|set -x)[^\n]*(AI_CATALOG_[A-Z]+_API_KEY|\$\{?AI_CATALOG)/, `Job ${id}: kein Ausgeben der Schlüssel`);
      assert.doesNotMatch(run, /^\s*(env|printenv|set -x)\s*$/m, `Job ${id}: kein Umgebungsdump`);
      for (const [name, value] of Object.entries(step.env ?? {})) {
        if (/secrets\./.test(String(value))) {
          assert.match(name, /^AI_CATALOG_(ANTHROPIC|OPENAI|OPENROUTER)_API_KEY$/, `Secret nur unter dokumentiertem Namen: ${name}`);
          assert.match(run, /node scripts\/ai\/catalog-check\.mjs/, 'Secrets nur am Check-Schritt');
        }
      }
    }
    for (const value of Object.values(job.env ?? {})) assert.doesNotMatch(String(value), /secrets\.AI_CATALOG/, `Job ${id}: Secrets nicht auf Job-Ebene`);
  }
  for (const value of Object.values(wf.env ?? {})) assert.doesNotMatch(String(value), /secrets\./, 'Secrets nicht auf Workflow-Ebene');
});

test('Workflow: Issue-Job öffnet nur bei Abweichungen und übergibt Titel/Text nicht per Shell-Interpolation', () => {
  // spec: AI-025 [M4]
  // acceptance: independent
  const wf = yaml(WF);
  const [, issueJob] = Object.entries(wf.jobs).find(([, j]) => j.permissions?.issues === 'write');
  assert.match(issueJob.if ?? '', /deviations/, 'Bedingung auf die Zahl der Abweichungen');
  for (const step of issueJob.steps ?? []) {
    // Ausdrücke `${{ … }}` direkt im Skript wären Skript-Injektion über Modellnamen der Anbieterlisten.
    assert.doesNotMatch(step.run ?? '', /\$\{\{/, 'keine ${{ }}-Ausdrücke in run des Issue-Jobs');
  }
});
