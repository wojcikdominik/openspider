/*
 * Zweck:      Schreibt mit Gemini Alternativtexte für Bilder der Seite; ein Wert je Bild
 * Typ:        Extraktion
 * Anzupassen: API_KEY; bei Bedarf MODEL, MAX_IMAGES, MIN_SIZE, ONLY_MISSING, PROMPT
 * Benötigt:   JavaScript-Rendering, eigener API-Schlüssel; jede Seite kostet Geld beim Anbieter
 *
 * Der Schlüssel steht im Klartext in der Konfiguration, und der Code läuft in der geprüften Seite: Nur auf Seiten verwenden,
 * denen du vertraust. Eine strenge Content-Security-Policy der Seite kann die Anfrage verhindern.
 * SPDX-License-Identifier: Apache-2.0
 */
const API_KEY = 'YOUR_API_KEY';
const MODEL = 'gemini-3.5-flash-lite';
const ENDPOINT = `https://generativelanguage.googleapis.com/v1beta/models/${MODEL}:generateContent`;
/** Höchstzahl der Bilder je Seite. */
const MAX_IMAGES = 5;
/** Kleinere Bilder (Pixel) sind meist Zählpixel und Symbole. */
const MIN_SIZE = 50;
/** true = nur Bilder ohne alt-Attribut. */
const ONLY_MISSING = true;
const PROMPT = 'Write an alt text for this image in the language of the page title. Use one sentence of at most 125 characters and return only the alt text.';

if (!API_KEY || API_KEY.startsWith('YOUR_')) return openspider.error('Kein API-Schlüssel eingetragen');

async function post(body) {
  const response = await fetch(ENDPOINT, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'x-goog-api-key': API_KEY },
    body: JSON.stringify(body),
  });
  const reply = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(`${response.status}: ${reply.error?.message ?? 'Anfrage fehlgeschlagen'}`);
  return reply;
}

/** Antworttext ohne Denkschritte. */
const textOf = (reply) => {
  const parts = reply.candidates?.[0]?.content?.parts ?? [];
  const text = parts.filter((part) => !part.thought).map((part) => part.text ?? '').join('').trim();
  if (!text) throw new Error('Keine Antwort erhalten');
  return text;
};

/** Lädt ein Bild; Formate, die das Modell nicht liest, sind ein Fehler. */
async function load(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Bild nicht geladen: ${response.status}`);
  const blob = await response.blob();
  if (!/^image\/(png|jpeg|webp)$/.test(blob.type)) throw new Error(`Bildformat nicht unterstützt: ${blob.type}`);
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve({ type: blob.type, dataUrl: reader.result });
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

const images = [...document.images]
  .filter((img) => (!ONLY_MISSING || !img.hasAttribute('alt')) && img.naturalWidth >= MIN_SIZE && img.naturalHeight >= MIN_SIZE)
  .map((img) => img.currentSrc || img.src);
const results = [];
for (const image of [...new Set(images)].slice(0, MAX_IMAGES)) {
  try {
    const { type, dataUrl } = await load(image);
    const question = `${PROMPT}\nPage title: ${document.title}`;
    const reply = await post({
      store: false,
      contents: [{ role: 'user', parts: [{ text: question }, { inlineData: { mimeType: type, data: dataUrl.split(',')[1] } }] }],
    });
    results.push({ image: image.slice(0, 500), alt: textOf(reply) });
  } catch (error) {
    results.push({ image: image.slice(0, 500), error: String(error.message ?? error) });
  }
}
return openspider.data(results);
