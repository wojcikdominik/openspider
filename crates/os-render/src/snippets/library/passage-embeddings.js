/*
 * Zweck:      Zerlegt den Hauptinhalt in Passagen und berechnet je Passage einen Vektor; ein Wert {passage, heading, vector} je Passage
 * Typ:        Extraktion
 * Anzupassen: API_KEY; bei Bedarf MAX_PASSAGE_CHARS, MODEL, ENDPOINT (Dienst mit derselben Schnittstelle)
 * Benötigt:   JavaScript-Rendering, eigener API-Schlüssel; jede Seite kostet Geld beim Anbieter
 *
 * Der Schlüssel steht im Klartext in der Konfiguration, und der Code läuft in der geprüften Seite: Nur auf Seiten verwenden,
 * denen du vertraust. Eine strenge Content-Security-Policy der Seite kann die Anfrage verhindern.
 * SPDX-License-Identifier: Apache-2.0
 */
const API_KEY = 'YOUR_API_KEY';
/** Höchstlänge einer Passage in Zeichen. */
const MAX_PASSAGE_CHARS = 1000;
const MODEL = 'text-embedding-3-small';
const ENDPOINT = 'https://api.openai.com/v1/embeddings';
/** Passagen je Anfrage. */
const BATCH = 100;

if (!API_KEY || API_KEY.startsWith('YOUR_')) return openspider.error('Kein API-Schlüssel eingetragen');

async function post(body) {
  const response = await fetch(ENDPOINT, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${API_KEY}` },
    body: JSON.stringify(body),
  });
  const reply = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(`${response.status}: ${reply.error?.message ?? 'Anfrage fehlgeschlagen'}`);
  return reply;
}

/** Teilt eine zu lange Zeile möglichst am Satzende, sonst an einem Leerzeichen. */
function pieces(line) {
  const out = [];
  while (line.length > MAX_PASSAGE_CHARS) {
    const part = line.slice(0, MAX_PASSAGE_CHARS);
    const sentence = Math.max(part.lastIndexOf('. '), part.lastIndexOf('! '), part.lastIndexOf('? ')) + 1;
    const cut = sentence || part.lastIndexOf(' ');
    const end = cut > 0 ? cut : MAX_PASSAGE_CHARS;
    out.push(line.slice(0, end).trim());
    line = line.slice(end).trim();
  }
  return line ? [...out, line] : out;
}

const lines = (element) => element.innerText.split('\n').map((line) => line.trim()).filter(Boolean);
const main = document.querySelector('main, [role="main"], article') ?? document.body;
const headings = [...main.querySelectorAll('h1, h2, h3, h4, h5, h6')].map((h) => lines(h).join(' ')).filter(Boolean);
const passages = [];
let heading = null;
let passage = '';
const close = () => {
  if (passage) passages.push({ passage, heading });
  passage = '';
};
// innerText liefert die Zeilen in Lesereihenfolge; eine Zeile, die der nächsten Überschrift gleicht, beginnt einen Abschnitt.
for (const line of lines(main)) {
  if (line === headings[0]) {
    close();
    heading = headings.shift();
    continue;
  }
  for (const piece of pieces(line)) {
    if (passage && passage.length + 1 + piece.length > MAX_PASSAGE_CHARS) close();
    passage += (passage ? '\n' : '') + piece;
  }
}
close();

const results = [];
for (let start = 0; start < passages.length; start += BATCH) {
  const batch = passages.slice(start, start + BATCH);
  const reply = await post({ model: MODEL, input: batch.map((p) => p.passage), encoding_format: 'float' });
  for (const { index, embedding } of reply.data) results[start + index] = { ...batch[index], vector: embedding };
}
return openspider.data(results);
