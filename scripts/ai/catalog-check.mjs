// Wöchentlicher CI-Check aus 08 AI-025 (Aktualität von Standardmodellen und Preistabelle), Workflow
// .github/workflows/ai-catalog-check.yml.
//
// Prüft jedes Standardmodell (Anbieter, Modell, Endpunkt) aus resources/ai/task-defaults.json gegen die Modellliste des
// Anbieters und die Preise aus resources/ai/pricing.json gegen die maschinenlesbaren Angaben des Anbieters (nur
// OpenRouter; bei Anbietern ohne maschinenlesbare Preise nur die Existenz der Modelle, Plan K4-21 offen). Dazu nach dem
// Nachtrag 24.11.2026 (Q00, N4): ein Standardmodell, dessen Abschaltdatum (Anthropic `retires_at`, OpenAI
// `shutdown_date`, OpenRouter `expiration_date`) gesetzt ist und höchstens 120 Tage nach dem Prüftag liegt, ist die
// Abweichung „Modell läuft aus am <Datum>“.
//
// Ausgabe: Liste der Abweichungen (Anbieter, Modell, Endpunkt, Art, alter und neuer Wert). Bei Abweichungen schreibt das
// Skript Titel und Text des Issues (Ausgabe „würde öffnen: …“, Datei `--issue-out`, in GitHub Actions die Job-Ausgaben
// `issue_title`/`issue_body`); das Issue selbst öffnet der eigene Job `issue` im Workflow. Das Skript öffnet nie ein Issue.
//
// Secrets (Repository-Secrets, legt der Eigentümer an; der Workflow reicht sie als gleichnamige Umgebungsvariablen durch):
//   AI_CATALOG_ANTHROPIC_API_KEY, AI_CATALOG_OPENAI_API_KEY, AI_CATALOG_OPENROUTER_API_KEY
// Ohne Secret wird der Anbieter übersprungen; ohne jedes Secret endet der Lauf erfolgreich mit Hinweis und sendet keinen
// Request. Werte werden nie ausgegeben.
//
// Fehler eines Anbieters (Festlegung des Orchestrators 02.12.2026, K08-N1): Jede Fehlermeldung nennt Anbieter, Endpunkt
// (ohne Schlüssel und ohne Abfrageparameter) und die Art des Fehlers (Timeout, Verbindung abgelehnt, sonstiger
// Verbindungsfehler, HTTP-Status, Antwort ohne JSON). Ein Anbieter, der nicht antwortet, bricht die Prüfung der anderen
// nicht ab: Er erscheint als „Nicht geprüft: <Anbieter> (<Grund>)“, die Abweichungen der übrigen Anbieter werden wie
// gewohnt gemeldet und als Issue übergeben. Der Lauf endet dann mit Exit-Code 1, aber erst nach der Ausgabe und nach
// der Übergabe des Issues. Ein nicht erreichbarer Anbieter allein (ohne Abweichungen) ergibt kein Issue. Für einen
// gestörten Anbieter wird nie „Modell fehlt“ gemeldet. Fehler der Konfiguration (Basis-URL, Dateien) brechen sofort ab.
//
// Aufruf: node scripts/ai/catalog-check.mjs [--today YYYY-MM-DD] [--defaults <datei>] [--pricing <datei>] [--issue-out <datei>]
// Feste Testuhr: `--today` oder AI_CATALOG_TODAY. Basis-URLs für Tests gegen den ai-mock: AI_CATALOG_BASE_URL_<ANBIETER>
// (nur https oder Loopback).
import { appendFileSync, writeFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { DEFAULTS_FILE, MAX_AGE_DAYS, PRICING_FILE, ROOT, defaultModelRefs, formatDay, parseDay, readJson, refKey, resolveToday } from './catalog-data.mjs';

/** Anbieter mit Modelllisten-Abgleich. `prices`: maschinenlesbare Preise in der Modellliste. */
export const PROVIDERS = {
  anthropic: {
    secret: 'AI_CATALOG_ANTHROPIC_API_KEY',
    baseEnv: 'AI_CATALOG_BASE_URL_ANTHROPIC',
    base: 'https://api.anthropic.com/v1',
    headers: key => ({ 'x-api-key': key, 'anthropic-version': '2023-06-01' }),
    expiry: 'retires_at',
    prices: false,
  },
  openai: {
    secret: 'AI_CATALOG_OPENAI_API_KEY',
    baseEnv: 'AI_CATALOG_BASE_URL_OPENAI',
    base: 'https://api.openai.com/v1',
    headers: key => ({ authorization: `Bearer ${key}` }),
    expiry: 'shutdown_date',
    prices: false,
  },
  openrouter: {
    secret: 'AI_CATALOG_OPENROUTER_API_KEY',
    baseEnv: 'AI_CATALOG_BASE_URL_OPENROUTER',
    base: 'https://openrouter.ai/api/v1',
    headers: key => ({ authorization: `Bearer ${key}` }),
    expiry: 'expiration_date',
    prices: true,
  },
};

/**
 * OpenRouter-Preisfelder (USD je Token bzw. je Request/Bild, als Zeichenkette) → Felder der Preistabelle (USD je
 * 1 Mio. Tokens bzw. USD). Verglichen wird nur, was auf beiden Seiten steht.
 */
export const OPENROUTER_PRICE_FIELDS = [
  ['input_per_million', 'prompt', 1e6],
  ['output_per_million', 'completion', 1e6],
  ['cache_read_per_million', 'input_cache_read', 1e6],
  ['cache_write_per_million', 'input_cache_write', 1e6],
  ['per_request', 'request', 1],
  ['per_image', 'image', 1],
];

/** Abschaltdatum der Modellliste → `YYYY-MM-DD` oder `null` (nicht gesetzt bzw. nicht lesbar). */
export function expiryDay(value) {
  if (value === null || value === undefined || value === '') return null;
  if (typeof value === 'number' && Number.isFinite(value)) {
    const ms = value > 1e11 ? value : value * 1000;
    return new Date(ms).toISOString().slice(0, 10);
  }
  if (typeof value === 'string' && parseDay(value.slice(0, 10)) !== null) return value.slice(0, 10);
  return null;
}

/** Antwort der Modellliste → Map Modell-ID → `{ expires, pricing }`. */
export function normalizeModelList(provider, body) {
  const field = PROVIDERS[provider]?.expiry;
  const models = new Map();
  for (const item of Array.isArray(body?.data) ? body.data : []) {
    if (typeof item?.id !== 'string') continue;
    models.set(item.id, { expires: field ? expiryDay(item[field]) : null, pricing: item.pricing ?? null });
  }
  return models;
}

const same = (a, b) => Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a), Math.abs(b));
const perUnit = (text, factor) => {
  const n = typeof text === 'number' ? text : typeof text === 'string' && text.trim() !== '' ? Number(text) : NaN;
  return Number.isFinite(n) ? Number((n * factor).toPrecision(12)) : null;
};

/**
 * Abgleich (reine Funktion). `refs`: Standardmodelle (defaultModelRefs), `prices`: Einträge der Preistabelle,
 * `lists`: Map Anbieter → normalisierte Modellliste (nur geprüfte Anbieter), `today`: Tage seit 1970-01-01 (UTC).
 * Ergebnis: Abweichungen `{ provider, model, endpoint, kind, old, new }`.
 */
export function compareCatalog({ refs, prices = [], lists, today, maxDays = MAX_AGE_DAYS }) {
  const deviations = [];
  const missing = new Set();
  for (const ref of refs) {
    const list = lists.get(ref.provider);
    if (!list) continue;
    const found = list.get(ref.model);
    if (!found) {
      missing.add(refKey(ref));
      deviations.push({ provider: ref.provider, model: ref.model, endpoint: ref.endpoint, kind: 'Modell fehlt', old: 'in der Modellliste', new: 'fehlt' });
      continue;
    }
    if (found.expires !== null && parseDay(found.expires) - today <= maxDays) {
      deviations.push({ provider: ref.provider, model: ref.model, endpoint: ref.endpoint, kind: `Modell läuft aus am ${found.expires}`, old: '–', new: found.expires });
    }
  }
  for (const entry of prices) {
    if (!PROVIDERS[entry.provider]?.prices) continue;
    const list = lists.get(entry.provider);
    if (!list) continue;
    const found = list.get(entry.model);
    if (!found) {
      if (!missing.has(refKey(entry))) {
        missing.add(refKey(entry));
        deviations.push({ provider: entry.provider, model: entry.model, endpoint: entry.endpoint, kind: 'Modell fehlt', old: 'in der Modellliste', new: 'fehlt' });
      }
      continue;
    }
    for (const [tableField, listField, factor] of OPENROUTER_PRICE_FIELDS) {
      if (typeof entry[tableField] !== 'number') continue;
      const current = perUnit(found.pricing?.[listField], factor);
      if (current === null || same(entry[tableField], current)) continue;
      deviations.push({ provider: entry.provider, model: entry.model, endpoint: entry.endpoint, kind: `Preis weicht ab (${tableField})`, old: entry[tableField], new: current });
    }
  }
  return deviations;
}

const cell = value => String(value).replace(/[\r\n]+/g, ' ').replace(/\|/g, '\\|').slice(0, 200);

/** Titel und Text des Issues zu den Abweichungen eines Prüflaufs. */
export function issueText({ deviations, today, checked = [], skipped = [], runUrl }) {
  const n = deviations.length;
  const title = `KI-Katalog-Check ${formatDay(today)}: ${n} ${n === 1 ? 'Abweichung' : 'Abweichungen'} bei Standardmodellen und Preisen (AI-025)`;
  const lines = [
    `Der wöchentliche KI-Katalog-Check (08 AI-025) hat am ${formatDay(today)} Abweichungen zwischen \`${DEFAULTS_FILE}\` bzw. \`${PRICING_FILE}\` und den Angaben der Anbieter gefunden.`,
    '',
    '| Anbieter | Modell | Endpunkt | Art der Abweichung | alter Wert | neuer Wert |',
    '|---|---|---|---|---|---|',
    ...deviations.map(d => `| ${cell(d.provider)} | ${cell(d.model)} | ${cell(d.endpoint)} | ${cell(d.kind)} | ${cell(d.old)} | ${cell(d.new)} |`),
    '',
    `Geprüfte Modelllisten: ${checked.length ? checked.join(', ') : '–'}.`,
  ];
  if (skipped.length) lines.push(`Nicht geprüft: ${skipped.join('; ')}.`);
  lines.push('Preise werden nur dort abgeglichen, wo der Anbieter sie maschinenlesbar angibt (OpenRouter); bei den übrigen Anbietern prüft der Check nur die Existenz der Modelle (Plan K4-21 offen), die Preise sichert das Prüfdatum im Release-Check.');
  lines.push('Geänderte Werte kommen nur mit einem Release in die App; die App lädt keinen Katalog nach.');
  if (runUrl) lines.push('', `Lauf: ${runUrl}`);
  return { title, body: `${lines.join('\n')}\n` };
}

/** Basis-URL eines Anbieters; eine Überschreibung ist nur mit https oder auf Loopback erlaubt (Tests gegen den ai-mock). */
export function baseUrl(provider, env) {
  const config = PROVIDERS[provider];
  const override = env[config.baseEnv];
  if (!override) return config.base;
  const url = new URL(override);
  const loopback = ['127.0.0.1', 'localhost', '[::1]'].includes(url.hostname);
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && loopback)) {
    throw new Error(`${config.baseEnv}: nur https oder Loopback erlaubt`);
  }
  return override.replace(/\/+$/, '');
}

/** Frist je Request an eine Modellliste. */
export const REQUEST_TIMEOUT_MS = 30_000;

/** Fehler beim Abruf der Modellliste eines Anbieters: `provider`, `endpoint` (ohne Abfrageparameter), `reason`. */
export class ProviderError extends Error {
  constructor(provider, endpoint, reason) {
    super(`${provider}: Modellliste ${endpoint} – ${reason}`);
    this.provider = provider;
    this.endpoint = endpoint;
    this.reason = reason;
  }
}

/** Art eines Netzwerkfehlers von `fetch` in Worten (Node: `TimeoutError`/`AbortError`, `TypeError` mit `cause.code`). */
export function failureReason(error) {
  if (error?.name === 'TimeoutError' || error?.name === 'AbortError') return `Timeout (keine Antwort binnen ${REQUEST_TIMEOUT_MS / 1000} s)`;
  const code = error?.cause?.code ?? error?.code;
  if (code === 'ECONNREFUSED') return 'Verbindung abgelehnt';
  if (code === 'ENOTFOUND' || code === 'EAI_AGAIN') return `Host nicht gefunden (${code})`;
  if (typeof code === 'string') return `Verbindungsfehler (${code})`;
  return 'Verbindungsfehler';
}

/** Lädt die Modellliste eines Anbieters (Anthropic seitenweise). Fehler des Anbieters als {@link ProviderError}. */
export async function fetchModelList(provider, { key, env, fetchImpl = fetch }) {
  const config = PROVIDERS[provider];
  const base = baseUrl(provider, env);
  const items = [];
  let after = null;
  for (let page = 0; page < 50; page += 1) {
    const url = new URL(`${base}/models`);
    if (provider === 'anthropic') {
      url.searchParams.set('limit', '1000');
      if (after) url.searchParams.set('after_id', after);
    }
    const endpoint = `${url.origin}${url.pathname}`;
    let response;
    let body;
    try {
      response = await fetchImpl(url, { headers: { accept: 'application/json', ...config.headers(key) }, redirect: 'manual', signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS) });
    } catch (error) {
      throw new ProviderError(provider, endpoint, failureReason(error));
    }
    if (!response.ok) throw new ProviderError(provider, endpoint, `HTTP ${response.status}`);
    try {
      body = await response.json();
    } catch (error) {
      throw new ProviderError(provider, endpoint, error?.name === 'SyntaxError' ? 'Antwort ist kein JSON' : failureReason(error));
    }
    items.push(...(Array.isArray(body?.data) ? body.data : []));
    if (provider !== 'anthropic' || body?.has_more !== true || typeof body?.last_id !== 'string') break;
    after = body.last_id;
  }
  return normalizeModelList(provider, { data: items });
}

/**
 * Ein Prüflauf. Ergebnis: `{ deviations, checked, skipped, failed, requests, issue }`; ohne Secrets kein Request.
 * `failed`: Anbieter, deren Modellliste nicht abrufbar war (`ProviderError`); sie stehen auch in `skipped`.
 */
export async function runCheck({ defaults, pricing, today, env, fetchImpl = fetch, log = console.log, logError = console.error }) {
  const refs = defaultModelRefs(defaults);
  const prices = pricing?.prices ?? [];
  const needed = [...new Set([...refs.map(r => r.provider), ...prices.filter(p => PROVIDERS[p.provider]?.prices).map(p => p.provider)])];
  const skipped = [];
  for (const provider of needed.filter(p => !PROVIDERS[p])) skipped.push(`${provider} (kein Modelllisten-Abgleich vorgesehen)`);
  const known = needed.filter(p => PROVIDERS[p]);
  const withKey = known.filter(p => (env[PROVIDERS[p].secret] ?? '') !== '');
  for (const provider of known.filter(p => !withKey.includes(p))) skipped.push(`${provider} (Secret ${PROVIDERS[provider].secret} nicht gesetzt)`);
  if (withKey.length === 0) {
    const names = Object.values(PROVIDERS).map(p => p.secret).join(', ');
    log(`Hinweis: Keine Secrets für den KI-Katalog-Check gesetzt (${names}); Prüfung übersprungen, kein Request gesendet.`);
    return { deviations: [], checked: [], skipped, failed: [], requests: 0, issue: null };
  }
  const lists = new Map();
  let requests = 0;
  const counting = (...args) => {
    requests += 1;
    return fetchImpl(...args);
  };
  const failed = [];
  for (const provider of withKey) {
    baseUrl(provider, env); // Konfigurationsfehler brechen sofort ab
    try {
      lists.set(provider, await fetchModelList(provider, { key: env[PROVIDERS[provider].secret], env, fetchImpl: counting }));
      log(`${provider}: Modellliste mit ${lists.get(provider).size} Modellen geladen.`);
    } catch (error) {
      if (!(error instanceof ProviderError)) throw error;
      failed.push(error);
      skipped.push(`${provider} (${error.reason}: ${error.endpoint})`);
      logError(`Fehler: ${error.message}`);
    }
  }
  const checked = withKey.filter(p => lists.has(p));
  for (const entry of skipped) log(`Nicht geprüft: ${entry}`);
  const deviations = compareCatalog({ refs, prices, lists, today });
  const runUrl = env.GITHUB_SERVER_URL && env.GITHUB_REPOSITORY && env.GITHUB_RUN_ID ? `${env.GITHUB_SERVER_URL}/${env.GITHUB_REPOSITORY}/actions/runs/${env.GITHUB_RUN_ID}` : undefined;
  const issue = deviations.length ? issueText({ deviations, today, checked, skipped, runUrl }) : null;
  return { deviations, checked, skipped, failed, requests, issue };
}

function writeOutputs(file, outputs) {
  let text = '';
  for (const [name, value] of Object.entries(outputs)) {
    if (String(value).includes('\n')) {
      const delimiter = `EOF_${randomUUID()}`;
      text += `${name}<<${delimiter}\n${value}\n${delimiter}\n`;
    } else {
      text += `${name}=${value}\n`;
    }
  }
  appendFileSync(file, text);
}

async function main(argv, env) {
  const { values } = parseArgs({ args: argv, options: { today: { type: 'string' }, defaults: { type: 'string' }, pricing: { type: 'string' }, 'issue-out': { type: 'string' } } });
  const today = resolveToday(values.today ?? env.AI_CATALOG_TODAY);
  const defaults = readJson(ROOT, values.defaults ?? DEFAULTS_FILE);
  const pricing = readJson(ROOT, values.pricing ?? PRICING_FILE);
  const actions = env.GITHUB_ACTIONS === 'true';
  const result = await runCheck({ defaults, pricing, today, env, log: message => console.log(actions && message.startsWith('Hinweis:') ? `::notice title=KI-Katalog-Check::${message}` : message) });
  for (const d of result.deviations) console.log(`Abweichung: ${d.provider} | ${d.model} | ${d.endpoint} | ${d.kind} | alt: ${d.old} | neu: ${d.new}`);
  if (result.issue) {
    console.log(`würde öffnen: ${result.issue.title}\n${result.issue.body}`);
    if (values['issue-out']) writeFileSync(resolve(values['issue-out']), `${JSON.stringify(result.issue, null, 2)}\n`);
  } else if (result.checked.length || result.failed.length) {
    console.log(`Keine Abweichung (Prüftag ${formatDay(today)}); kein Issue.`);
  }
  if (env.GITHUB_OUTPUT) {
    writeOutputs(env.GITHUB_OUTPUT, { deviations: result.deviations.length, ...(result.issue ? { issue_title: result.issue.title, issue_body: result.issue.body } : {}) });
  }
  if (env.GITHUB_STEP_SUMMARY) {
    const state = result.checked.length || result.failed.length ? 'keine Abweichung' : 'übersprungen (keine Secrets), kein Request';
    appendFileSync(env.GITHUB_STEP_SUMMARY, result.issue ? `\n${result.issue.body}` : `\n**KI-Katalog-Check:** ${state}\n`);
    for (const failure of result.failed) appendFileSync(env.GITHUB_STEP_SUMMARY, `\n**Nicht geprüft:** ${failure.message}\n`);
  }
  // Erst nach Ausgabe und Übergabe des Issues: ein gestörter Anbieter macht den Lauf rot.
  for (const failure of result.failed) if (actions) console.log(`::error title=KI-Katalog-Check::${failure.message}`);
  if (result.failed.length) process.exitCode = 1;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2), process.env).catch(error => {
    console.error(error.message);
    if (process.env.GITHUB_ACTIONS === 'true') console.log(`::error title=KI-Katalog-Check::${error.message}`);
    process.exitCode = 1;
  });
}
