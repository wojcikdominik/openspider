// acceptance: independent
// Unabhängige Abnahme S1d (OUT-274 Nachtrag 14.12.2026, OUT-275 Abschnitt „Docker-Image“): Vorgabe des Zielschutzes im
// Image, statisch gegen Dockerfile und smoke.mjs geprüft, ohne ein Image zu bauen und ohne Docker.
// Lauf: node --test packaging/docker/acceptance-s1d-docker.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { ALLOW_PRIVATE_TARGETS, BLOCKED_PRIVATE_TARGET, blockedByDefault } from './smoke.mjs';

const root = resolve(import.meta.dirname, '../..');
const read = path => readFileSync(join(root, path), 'utf8');
const VAR = 'OPENSPIDER_PRIVATE_TARGETS';

/** Dockerfile in logische Anweisungen (Fortsetzungszeilen zusammengefasst, Kommentarzeilen entfernt). */
function instructions(text) {
  const out = [];
  let current = '';
  for (const raw of text.split('\n')) {
    const line = raw.trimEnd();
    if (line.trim().startsWith('#')) continue;
    if (!current && !line.trim()) continue;
    current += (current ? ' ' : '') + line.replace(/\\$/, '').trim();
    if (!line.endsWith('\\')) { out.push(current); current = ''; }
  }
  if (current) out.push(current);
  return out.map(text => ({ keyword: text.split(/\s+/)[0].toUpperCase(), text }));
}

/** Anweisungen der letzten Stufe (das ausgelieferte Image). */
function finalStage(list) {
  const last = list.map(i => i.keyword).lastIndexOf('FROM');
  assert.ok(last >= 0, 'Dockerfile ohne FROM');
  return list.slice(last);
}

/** Paare aus ENV-Anweisungen (`ENV a=b c=d` und die alte Form `ENV a b`). */
function envPairs(instruction) {
  const rest = instruction.text.replace(/^ENV\s+/i, '');
  if (!rest.includes('=')) {
    const [key, ...value] = rest.split(/\s+/);
    return [[key, value.join(' ')]];
  }
  return [...rest.matchAll(/([A-Za-z_][A-Za-z0-9_]*)=("([^"]*)"|'([^']*)'|\S*)/g)]
    .map(m => [m[1], m[3] ?? m[4] ?? m[2]]);
}

// spec: OUT-274
// spec: OUT-275
// OUT-274 Nachtrag 14.12.2026: „Das Image setzt OPENSPIDER_PRIVATE_TARGETS=block als Vorgabe“.
test('S1d Docker: die letzte Stufe setzt OPENSPIDER_PRIVATE_TARGETS=block per ENV', () => {
  const stage = finalStage(instructions(read('packaging/docker/Dockerfile')));
  const values = stage.filter(i => i.keyword === 'ENV').flatMap(envPairs).filter(([k]) => k === VAR).map(([, v]) => v);
  assert.ok(values.length >= 1, `${VAR} fehlt in den ENV-Anweisungen der letzten Stufe`);
  // Wirksam ist die letzte Zuweisung; sie muss `block` sein (keine spätere Überschreibung im Image).
  assert.equal(values.at(-1), 'block', `letzte Zuweisung von ${VAR}: ${values.at(-1)}`);
  assert.ok(values.every(v => v === 'block'), `${VAR} wird im Image auch anders gesetzt: ${values.join(', ')}`);
});

// spec: OUT-274
// spec: OUT-275
// OUT-275 Docker-Image: „Abschalten: docker run -e OPENSPIDER_PRIVATE_TARGETS=allow …“ – nur zur Laufzeit. Ein ARG
// wäre beim Bauen abschaltbar (`--build-arg`) und ist deshalb keine feste Vorgabe; der Wert hängt an keiner Variable.
test('S1d Docker: kein ARG und keine Build-Variable bestimmt die Vorgabe', () => {
  const list = instructions(read('packaging/docker/Dockerfile'));
  for (const i of list.filter(i => i.keyword === 'ARG')) {
    assert.ok(!new RegExp(`\\b${VAR}\\b`).test(i.text), `ARG mit ${VAR}: ${i.text}`);
  }
  const stage = finalStage(list);
  for (const i of stage.filter(i => i.keyword === 'ENV')) {
    for (const [k, v] of envPairs(i)) {
      if (k === VAR) assert.ok(!v.includes('$'), `Vorgabe hängt an einer Variable: ${i.text}`);
    }
  }
  // Keine RUN-Anweisung legt eine Datei an, die die Variable setzt (z. B. ein Profil- oder Starter-Skript).
  for (const i of stage.filter(i => i.keyword === 'RUN')) {
    assert.ok(!i.text.includes(VAR), `RUN berührt ${VAR}: ${i.text}`);
  }
});

// spec: OUT-274
// spec: OUT-275
// OUT-274 Ausgabe: „Image mit Einstiegspunkt openspider“; OUT-275: abschaltbar nur per `-e …=allow`. Ein Einstiegsskript
// könnte die Variable überschreiben; der Einstiegspunkt ruft das Binary daher direkt auf (ein Init wie tini, das nur
// Signale weiterreicht, ist zulässig, solange es kein Skript ist).
test('S1d Docker: der Einstiegspunkt ist das Binary, kein Skript, das die Variable überschreiben könnte', () => {
  const stage = finalStage(instructions(read('packaging/docker/Dockerfile')));
  const entries = stage.filter(i => i.keyword === 'ENTRYPOINT');
  assert.equal(entries.length, 1, `ENTRYPOINT in der letzten Stufe: ${entries.length}`);
  const json = entries[0].text.replace(/^ENTRYPOINT\s+/i, '');
  let argv;
  assert.doesNotThrow(() => { argv = JSON.parse(json); }, `ENTRYPOINT nicht in Exec-Form (Shell-Form startet eine Shell): ${json}`);
  assert.ok(Array.isArray(argv) && argv.length >= 1, json);
  assert.match(argv.at(-1), /(^|\/)openspider$/, `letztes Element ist nicht das Binary: ${json}`);
  for (const part of argv) {
    assert.ok(!/\.(sh|bash)$/.test(part) && !/(^|\/)(sh|bash|env)$/.test(part), `Skript oder Shell im Einstiegspunkt: ${part}`);
    assert.ok(!part.includes(VAR), `Einstiegspunkt setzt ${VAR}: ${part}`);
  }
  // CMD darf die Variable ebenfalls nicht setzen.
  for (const i of stage.filter(i => i.keyword === 'CMD')) assert.ok(!i.text.includes(VAR), i.text);
  // Die übrigen ins Image kopierten Dateien setzen die Variable nicht (der Chromium-Starter wird nur für das Rendering
  // aufgerufen; geprüft wird trotzdem, dass er den Zielschutz nicht anfasst).
  for (const i of stage.filter(i => i.keyword === 'COPY' && !i.text.includes('--from='))) {
    const src = i.text.replace(/^COPY\s+/i, '').split(/\s+/).filter(t => !t.startsWith('--'));
    for (const file of src.slice(0, -1)) {
      assert.ok(!read(join('packaging/docker', file)).includes(VAR), `${file} setzt ${VAR}`);
    }
  }
});

// spec: OUT-274
// spec: OUT-275
// OUT-274 Nachtrag (Smoke-Test): „Die Smoke-Crawls gegen os-testsite auf Loopback setzen OPENSPIDER_PRIVATE_TARGETS=allow
// ausdrücklich“; OUT-275 Docker: „Abschalten: docker run -e OPENSPIDER_PRIVATE_TARGETS=allow“ – also als `-e`, nicht als
// Schalter.
test('S1d Docker: der Smoke-Test schaltet den Schutz für Loopback-Crawls nur über -e OPENSPIDER_PRIVATE_TARGETS=allow ab', () => {
  assert.deepEqual(ALLOW_PRIVATE_TARGETS, ['-e', `${VAR}=allow`]);
  assert.equal(BLOCKED_PRIVATE_TARGET, 'Blocked (private target)');
  const smoke = read('packaging/docker/smoke.mjs');
  // Jeder `docker run` mit `--crawl` steht entweder mit ALLOW_PRIVATE_TARGETS oder im eigenen Fall des Zielschutzes.
  const calls = [...smoke.matchAll(/run\('docker',\s*\[\s*'run'[\s\S]*?\]\s*(?:,\s*\{[^}]*\})?\)/g)].map(m => m[0]);
  const crawling = calls.filter(c => c.includes("'--crawl'"));
  assert.ok(crawling.length >= 2, `zu wenige Crawl-Aufrufe gefunden: ${crawling.length}`);
  const unprotected = crawling.filter(c => !c.includes('...ALLOW_PRIVATE_TARGETS'));
  // Genau ein Crawl-Aufruf läuft ohne die Variable: der Fall, der die Vorgabe prüft (Parameter `extra`).
  assert.equal(unprotected.length, 1, `Crawl-Aufrufe ohne ALLOW_PRIVATE_TARGETS:\n${unprotected.join('\n')}`);
  assert.match(unprotected[0], /\.\.\.extra/);
  // Der Schalter `--private-targets allow` hebt die Vorgabe nicht auf; der Smoke-Test nutzt ihn nirgends als Abschaltung.
  for (const c of calls.filter(c => c.includes('...ALLOW_PRIVATE_TARGETS'))) assert.ok(!c.includes("'--private-targets'"), c);
});

// spec: OUT-274
// spec: OUT-275
// OUT-274 Nachtrag: „ein weiterer Smoke-Fall ohne diese Angabe prüft die Vorgabe des Images (Loopback-Ziel endet als
// Blocked (private target), der Fixture-Server zählt 0 Requests)“. Die Auswertung des Falls ist eine reine Funktion.
test('S1d Docker: die Auswertung des Vorgabe-Falls verlangt genau die Start-URL mit 0 und Blocked und 0 Requests', () => {
  const start = 'http://127.0.0.1:4100/';
  const header = ['Address', 'Content Type', 'Status Code', 'Status'];
  const blocked = [header, [start, '', '0', BLOCKED_PRIVATE_TARGET]];
  assert.deepEqual(blockedByDefault(blocked, start, 0), []);
  // Ein Request am Fixture-Server ist ein Befund, auch wenn der Export stimmt.
  assert.notDeepEqual(blockedByDefault(blocked, start, 1), []);
  // Abgerufene Start-URL (Schutz nicht wirksam) ist ein Befund.
  assert.notDeepEqual(blockedByDefault([header, [start, 'text/html', '200', 'OK']], start, 0), []);
  // Weitere URLs im Export sind ein Befund (es darf nur die Start-URL geben).
  assert.notDeepEqual(blockedByDefault([...blocked, [`${start}a`, '', '0', BLOCKED_PRIVATE_TARGET]], start, 0), []);
  // Anderer Grund (z. B. Verbindungsfehler) ist kein „Blocked (private target)“.
  assert.notDeepEqual(blockedByDefault([header, [start, '', '0', 'Connection Refused']], start, 0), []);
});
