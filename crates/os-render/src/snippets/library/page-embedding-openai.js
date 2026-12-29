/*
 * Zweck:      Berechnet mit OpenAI einen Vektor (Embedding) aus dem Seitentext
 * Typ:        Extraktion
 * Anzupassen: API_KEY; bei Bedarf MODEL, MAX_CHARS
 * Benötigt:   JavaScript-Rendering, eigener API-Schlüssel; jede Seite kostet Geld beim Anbieter
 *
 * Der Schlüssel steht im Klartext in der Konfiguration, und der Code läuft in der geprüften Seite: Nur auf Seiten verwenden,
 * denen du vertraust. Eine strenge Content-Security-Policy der Seite kann die Anfrage verhindern.
 * SPDX-License-Identifier: Apache-2.0
 */
const API_KEY = 'YOUR_API_KEY';
const MODEL = 'text-embedding-3-small';
const ENDPOINT = 'https://api.openai.com/v1/embeddings';
/** Zeichen des Seitentexts, die gesendet werden. */
const MAX_CHARS = 5000;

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

const main = document.querySelector('main, [role="main"], article') ?? document.body;
const text = main.innerText.trim().slice(0, MAX_CHARS);
if (!text) return openspider.data([]);
const reply = await post({ model: MODEL, input: [text], encoding_format: 'float' });
// Als Text, damit der Vektor in einer Zelle steht und nicht je Zahl eine Spalte füllt.
return openspider.data(JSON.stringify(reply.data[0].embedding));
