// Zeichnet die Modelllisten des ai-mock (crates/os-testsite, `AiMock::fixtures()`, Modelllisten aus
// `mocks/ai/response.rs` → `models()`) für die Tests des KI-Katalog-Checks (08 AI-025) auf.
//
// Der ai-mock läuft nur im Rust-Testprozess (es gibt kein Programm, das ihn startet). Aufgezeichnet wird deshalb aus
// einem Rust-Test, der `MockServer::start(AiMock::fixtures().registrations())` startet und dieses Skript als Kindprozess
// aufruft (Ablauf und Lauf im Bericht docs/plan/M4-reports/k08.md):
//   node tests/ai-catalog/record-mock-models.mjs <mock-url, z. B. http://127.0.0.1:PORT> <zielordner>
// Die Abschaltdaten des Mocks hängen vom Aufnahmetag ab (heute + 30/200 Tage); er steht in `meta.json` und ist die
// Testuhr der Tests.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const MOCK_LIST_PATHS = {
  anthropic: '/anthropic/v1/models',
  openai: '/openai/v1/models',
  openrouter: '/openrouter/api/v1/models',
};

const [mock, out] = process.argv.slice(2);
if (!mock || !out) {
  console.error('Aufruf: node tests/ai-catalog/record-mock-models.mjs <mock-url> <zielordner>');
  process.exit(2);
}
const base = new URL(mock);
if (!['127.0.0.1', 'localhost', '[::1]'].includes(base.hostname)) {
  console.error('nur ein ai-mock auf Loopback');
  process.exit(2);
}
const dir = resolve(out);
mkdirSync(dir, { recursive: true });
for (const [provider, path] of Object.entries(MOCK_LIST_PATHS)) {
  const response = await fetch(new URL(path, base), { headers: { authorization: 'Bearer fixture-key', 'x-api-key': 'fixture-key' } });
  if (!response.ok) throw new Error(`${provider}: HTTP ${response.status}`);
  writeFileSync(join(dir, `${provider}.json`), `${JSON.stringify(await response.json(), null, 2)}\n`);
}
writeFileSync(join(dir, 'meta.json'), `${JSON.stringify({
  recorded_on: new Date().toISOString().slice(0, 10),
  source: 'ai-mock (crates/os-testsite/src/mocks/ai/response.rs, models()), AiMock::fixtures()',
  paths: MOCK_LIST_PATHS,
}, null, 2)}\n`);
console.log(`aufgezeichnet: ${Object.keys(MOCK_LIST_PATHS).join(', ')} → ${dir}`);
