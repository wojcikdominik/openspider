// Wiedergabe der aufgezeichneten ai-mock-Modelllisten (tests/ai-catalog/fixtures/mock-models, Aufnahme mit
// record-mock-models.mjs aus dem laufenden ai-mock) für die Tests des KI-Katalog-Checks (08 AI-025).
//
// Gleiche Pfade wie der ai-mock unter `MockServer` (`/anthropic/v1/models`, `/openai/v1/models`,
// `/openrouter/api/v1/models`), Modelllisten zur Laufzeit austauschbar (wie `AiMock::set_models`), Request-Log wie
// `GET /__mock/log` (Schlüssel geschwärzt). Nur Loopback.
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const RECORDING_DIR = join(dirname(fileURLToPath(import.meta.url)), 'fixtures', 'mock-models');
const PATHS = { anthropic: '/anthropic/v1/models', openai: '/openai/v1/models', openrouter: '/openrouter/api/v1/models' };

/** Aufgezeichnete Modellliste eines Anbieters (frische Kopie). */
export function recordedList(provider) {
  return JSON.parse(readFileSync(join(RECORDING_DIR, `${provider}.json`), 'utf8'));
}

/** Aufnahmetag der Modelllisten = Testuhr (die Abschaltdaten des Mocks sind relativ dazu). */
export function recordedOn() {
  return JSON.parse(readFileSync(join(RECORDING_DIR, 'meta.json'), 'utf8')).recorded_on;
}

export async function startReplay() {
  const lists = Object.fromEntries(Object.keys(PATHS).map(p => [p, recordedList(p)]));
  const log = [];
  const status = {};
  const server = createServer((req, res) => {
    const path = new URL(req.url, 'http://127.0.0.1').pathname;
    if (path === '/__mock/log') {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(log));
      return;
    }
    const headers = Object.fromEntries(Object.entries(req.headers).map(([k, v]) => [k, ['authorization', 'x-api-key'].includes(k) ? '[REDACTED]' : v]));
    log.push({ method: req.method, path, url: req.url, headers });
    const provider = Object.keys(PATHS).find(p => PATHS[p] === path);
    if (!provider || req.method !== 'GET') {
      res.writeHead(404, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { type: 'not_found', message: 'Unknown AI endpoint' } }));
      return;
    }
    if (status[provider]) {
      res.writeHead(status[provider], { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { type: 'mock_error', message: `status ${status[provider]}` } }));
      return;
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify(lists[provider]));
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const base = `http://127.0.0.1:${server.address().port}`;
  return {
    base,
    log,
    /** Basis-URLs für scripts/ai/catalog-check.mjs. */
    env: {
      AI_CATALOG_BASE_URL_ANTHROPIC: `${base}/anthropic/v1`,
      AI_CATALOG_BASE_URL_OPENAI: `${base}/openai/v1`,
      AI_CATALOG_BASE_URL_OPENROUTER: `${base}/openrouter/api/v1`,
    },
    setModels(provider, body) {
      lists[provider] = body;
    },
    /** Antwortet für diesen Anbieter mit dem HTTP-Status (Fehlerszenario). */
    setStatus(provider, code) {
      status[provider] = code;
    },
    close: () => new Promise(resolve => server.close(resolve)),
  };
}
