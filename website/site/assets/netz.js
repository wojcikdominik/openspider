// Das Netz auf der Startseite: Uhr, Wiederholung, und die Spinne läuft auf den echten Fäden zur gewählten Seite.
// Ohne dieses Skript steht das Netz vollständig da, und jede Adresse ist ein Link.
(() => {
  const netz = document.getElementById('netz');
  if (!netz) return;
  const auftakt = netz.closest('.auftakt'), akte = document.getElementById('akte');
  const inhalt = akte.querySelector('.akte-inhalt'), anfang = inhalt.innerHTML;
  const spinne = netz.querySelector('.spinne'), pupillen = netz.querySelector('.pupillen');
  const svg = netz.querySelector('.faeden'), wege = [...netz.querySelectorAll('.wege path')];
  const ruhig = matchMedia('(prefers-reduced-motion: reduce)'), schmal = matchMedia('(max-width: 899px)'), breit = matchMedia('(min-width: 1200px)');
  const DAUER = 2939;
  const oeffnen = document.getElementById('oeffnen'), inapp = document.getElementById('inapp'), stil = (e, n) => +e.style.getPropertyValue(n);
  const fenster = document.getElementById('fenster'), bild = fenster.querySelector('img');
  const knoten = new Map();
  let wahl = null, lauf = 0, uhrLauf = 0;
  auftakt.classList.add('zaehlt');

  // Aus den Links werden Schalter: Auswählen zeigt die Akte, der Link zur Seite steht darin.
  // Das ganze Netz ist ein Tab-Stopp, darin wandern die Pfeiltasten.
  let i = 0;
  for (const li of netz.querySelectorAll('.knoten li:not(.rest)')) {
    const link = li.firstElementChild, knopf = document.createElement('button');
    knopf.type = 'button';
    knopf.tabIndex = -1;
    knopf.innerHTML = link.innerHTML;
    knopf.setAttribute('aria-pressed', 'false');
    const k = { li, knopf, href: link.getAttribute('href'), ...link.dataset, x: stil(li, '--x'), y: stil(li, '--y') };
    if (k.app) k.app = JSON.parse(k.app);
    if (k.von) k.faden = wege[i++];
    k.zeit = stil(li, '--m');
    link.replaceWith(knopf);
    knoten.set(k.pfad, k);
    let warten;
    li.addEventListener('pointerenter', (e) => { if (e.pointerType === 'mouse' && !schmal.matches && !fenster.open) warten = setTimeout(waehle, 90, k); });
    li.addEventListener('pointerleave', () => clearTimeout(warten));
    knopf.addEventListener('focus', () => { stopp(k); if (knopf.matches(':focus-visible')) waehle(k); });
    // Klick, Enter und Leertaste wählen. Gibt es ein Bild aus der App, klappt es auf dem Rechner gleich auf.
    knopf.addEventListener('click', () => { clearTimeout(warten); waehle(k); if (!schmal.matches) klappeAuf(k); });
  }
  const alle = [...knoten.values()];
  const stopp = (k) => { for (const n of alle) n.knopf.tabIndex = n === k ? 0 : -1; };
  stopp(alle[0]);
  const hilfe = document.createElement('p');
  hilfe.id = 'netz-hilfe'; hilfe.className = 'nur-vorlesen';
  hilfe.textContent = 'Mit den Pfeiltasten wanderst du durch das Netz, mit Enter wählst du eine Adresse.';
  netz.append(hilfe);
  alle[0].knopf.setAttribute('aria-describedby', hilfe.id);

  const RICHTUNG = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  function nachbar(k, taste) {
    if (taste === 'Home') return alle[0];
    if (schmal.matches) {
      const seiten = alle.filter((n) => n.title), n = seiten.indexOf(k);
      if (taste === 'ArrowUp') return seiten[n - 1];
      if (taste === 'ArrowDown') return seiten[n + 1];
      return taste === 'ArrowLeft' ? knoten.get(k.von) : seiten.find((s) => s.von === k.pfad);
    }
    // Im Netz zählt, was in Pfeilrichtung am nächsten liegt; Abweichung zur Seite wiegt doppelt.
    const [dx, dy] = RICHTUNG[taste];
    let best, wert = Infinity;
    for (const n of alle) {
      const x = n.x - k.x, y = n.y - k.y, vor = x * dx + y * dy, quer = Math.abs(x * dy) + Math.abs(y * dx);
      if (vor > 0.5 && quer <= vor * 1.8 && vor + 2 * quer < wert) { wert = vor + 2 * quer; best = n; }
    }
    return best;
  }
  document.getElementById('knoten').addEventListener('keydown', (e) => {
    if (!(e.key in RICHTUNG) && e.key !== 'Home') return;
    const k = alle.find((n) => n.knopf === e.target);
    if (!k) return;
    e.preventDefault();
    if (fenster.open) fenster.close();
    nachbar(k, e.key)?.knopf.focus();
  });

  // Je Adresse gibt es zwei Ansichten aus der App, der Knopf im Fenster wechselt zwischen ihnen.
  const NAME = { url: 'URL-Details', serp: 'Suchergebnis' }, wechsel = document.getElementById('wechsel');
  let ansicht = '';
  function zeige(k, art) {
    ansicht = art;
    const v = k.app[art];
    Object.assign(bild, { width: v.width, height: v.height, alt: v.alt, sizes: schmal.matches ? '75svh' : '780px', srcset: v.srcset });
    wechsel.textContent = NAME[art === 'url' ? 'serp' : 'url'];
  }
  wechsel.addEventListener('click', () => zeige(wahl, ansicht === 'url' ? 'serp' : 'url'));
  function klappeAuf(k) {
    if (!k.app) return;
    zeige(k, Object.keys(k.app)[0]);
    if (fenster.open) return;
    if (!breit.matches) { fenster.showModal(); return; } // zu wenig Platz neben dem Text
    fenster.setAttribute('open', ''); // show() würde den Fokus holen und die Seite verschieben
    const f = fenster.getBoundingClientRect(), p = k.knopf.getBoundingClientRect();
    fenster.style.setProperty('--ux', `${p.left + 14 - f.left}px`);
    fenster.style.setProperty('--uy', `${p.top + 14 - f.top}px`);
  }
  document.getElementById('zu').addEventListener('click', () => { fenster.close(); if (!schmal.matches) wahl?.knopf.focus({ preventScroll: true }); });
  fenster.addEventListener('click', (e) => { if (e.target === fenster) fenster.close(); });
  auftakt.addEventListener('keydown', (e) => { if (e.key === 'Escape' && fenster.open) { fenster.close(); wahl?.knopf.focus({ preventScroll: true }); } });
  auftakt.addEventListener('pointerdown', (e) => { if (fenster.open && !fenster.contains(e.target) && !akte.contains(e.target)) fenster.close(); });
  inapp.addEventListener('click', () => klappeAuf(wahl));

  const wurzel = knoten.get('/');
  // Zeitpunkte, zu denen eine Antwort da war: eigene Adressen und die Fäden nach draußen.
  const antworten = [...[...knoten.values()].map((k) => k.li), ...wege.filter((w) => w.matches('.fort'))].map((e) => stil(e, '--t') + stil(e, '--m'));
  let ort = wurzel, unterwegs = null, stelle = [0, 0];

  const ahnen = (k) => { const a = [k]; while (k.von) a.push(k = knoten.get(k.von)); return a; };
  function route(von, nach) {
    const a = ahnen(von), b = ahnen(nach), treff = a.find((k) => b.includes(k));
    return [...a.slice(0, a.indexOf(treff) + 1), ...b.slice(0, b.indexOf(treff)).reverse()];
  }
  const punkt = (k) => {
    if (!schmal.matches) { const s = svg.getBoundingClientRect().width / 1200; return [k.x * s, k.y * s]; }
    return [k === wurzel ? 0 : 30 * stil(k.li, '--d'), k.li.offsetTop];
  };
  // Schmal führt der Weg erst waagerecht zum Faden der Elternseite, dann senkrecht daran entlang.
  function linie(stationen) {
    const p = [];
    stationen.forEach((k, n) => {
      const q = punkt(k), v = stationen[n - 1];
      if (v && schmal.matches) { const w = punkt(v); p.push(v.von === k.pfad ? [q[0], w[1]] : [w[0], q[1]]); }
      p.push(q);
    });
    return p;
  }
  const setze = ([x, y]) => { stelle = [x, y]; spinne.style.transform = `translate(${x}px,${y}px)`; };
  const schaue = (dx, dy) => { const l = Math.hypot(dx, dy) || 1; pupillen.style.transform = `translate(${(dx / l) * 3}px,${(dy / l) * 3}px)`; };

  function laufe(nach) {
    cancelAnimationFrame(lauf);
    let stationen = route(unterwegs ?? ort, nach);
    let p = linie(stationen);
    if (unterwegs) p = stationen[1] === ort ? [stelle, ...linie(stationen.slice(1))] : [stelle, ...p];
    const start = unterwegs ?? ort;
    if (ruhig.matches) { ort = nach; unterwegs = null; setze(punkt(nach)); return; }
    const laengen = p.slice(1).map((q, n) => Math.hypot(q[0] - p[n][0], q[1] - p[n][1]));
    const gesamt = laengen.reduce((a, b) => a + b, 0);
    if (gesamt < 1) { ort = nach; unterwegs = null; return; }
    const zeit = Math.min(1100, 160 + gesamt * 1.15);
    ort = start;
    netz.classList.add('laeuft');
    let t0;
    const schritt = (t) => {
      t0 ??= t;
      const f = Math.min(1, (t - t0) / zeit);
      let rest = gesamt * (f < 0.5 ? 2 * f * f : 1 - 2 * (1 - f) ** 2), n = 0;
      while (n < laengen.length - 1 && rest > laengen[n]) rest -= laengen[n++];
      const g = laengen[n] ? Math.min(1, rest / laengen[n]) : 1;
      setze([p[n][0] + (p[n + 1][0] - p[n][0]) * g, p[n][1] + (p[n + 1][1] - p[n][1]) * g]);
      schaue(p[n + 1][0] - p[n][0], p[n + 1][1] - p[n][1]);
      // Zuletzt passierte Station merken, damit eine neue Wahl unterwegs auf den Fäden bleibt.
      const nah = stationen.reduce((a, k) => { const q = punkt(k), d = Math.hypot(q[0] - stelle[0], q[1] - stelle[1]); return d < a[1] ? [k, d] : a; }, [start, Infinity])[0];
      unterwegs = nah;
      if (f < 1) { lauf = requestAnimationFrame(schritt); return; }
      ort = nach; unterwegs = null;
      netz.classList.remove('laeuft');
      pupillen.style.transform = '';
    };
    lauf = requestAnimationFrame(schritt);
  }

  const zeile = (text, klasse) => { const p = document.createElement('p'); p.textContent = text; if (klasse) p.className = klasse; return p; };
  function waehle(k) {
    if (wahl === k) return;
    fertig();
    wahl?.knopf.setAttribute('aria-pressed', 'false');
    for (const w of wege) w.classList.remove('an');
    wahl = k;
    k.knopf.setAttribute('aria-pressed', 'true');
    for (const a of ahnen(k)) a.faden?.classList.add('an');
    const teile = [zeile(k.title ?? k.pfad.split('?')[0], 'akte-titel')];
    teile.push(zeile(`Status ${k.status} in ${k.zeit} ms${k.woerter ? `, ${k.woerter} Wörter` : ''}. ${k.von ? `Gefunden auf ${k.von === '/' ? 'der Startseite' : k.von}.` : 'Hier fing der Crawl an.'}`));
    if (k.befund) teile.push(zeile(k.befund, 'befundzeile'));
    oeffnen.hidden = !k.title || k === wurzel;
    oeffnen.href = k.href;
    inapp.hidden = !k.app;
    stopp(k);
    inhalt.replaceChildren(...teile);
    spinne.classList.toggle('fern', k !== wurzel);
    laufe(k);
  }

  function fertig() {
    cancelAnimationFrame(uhrLauf);
    auftakt.classList.add('steht');
    const uhr = document.getElementById('uhr');
    if (uhr) { uhr.textContent = (DAUER / 1000).toFixed(2).replace('.', ','); document.getElementById('zahl').textContent = antworten.length; }
  }
  function crawle(faktor) {
    cancelAnimationFrame(uhrLauf); cancelAnimationFrame(lauf);
    wahl?.knopf.setAttribute('aria-pressed', 'false');
    for (const w of wege) w.classList.remove('an');
    wahl = null; ort = wurzel; unterwegs = null; setze([0, 0]);
    netz.classList.remove('laeuft'); pupillen.style.transform = '';
    inhalt.innerHTML = anfang; oeffnen.hidden = true; inapp.hidden = true; if (fenster.open) fenster.close(); spinne.classList.remove('fern');
    if (ruhig.matches) return;
    auftakt.style.setProperty('--z', faktor);
    auftakt.classList.add('steht');
    void netz.offsetWidth;
    auftakt.classList.remove('steht');
    zaehle(performance.now(), faktor);
  }
  function zaehle(t0, faktor) {
    const uhr = document.getElementById('uhr'), zahl = document.getElementById('zahl');
    inhalt.setAttribute('aria-live', 'off');
    const tick = (t) => {
      const ms = Math.max(0, t - t0) / faktor;
      if (ms >= DAUER) { fertig(); inhalt.setAttribute('aria-live', 'polite'); return; }
      uhr.textContent = (ms / 1000).toFixed(2).replace('.', ',');
      zahl.textContent = antworten.filter((a) => a <= ms).length;
      uhrLauf = requestAnimationFrame(tick);
    };
    uhrLauf = requestAnimationFrame(tick);
  }

  const taten = akte.querySelector('.akte-taten');
  taten.hidden = false;
  if (ruhig.matches) for (const id of ['nochmal', 'zeitlupe']) document.getElementById(id).hidden = true;
  document.getElementById('nochmal').addEventListener('click', () => crawle(1));
  document.getElementById('zeitlupe').addEventListener('click', () => crawle(10));
  addEventListener('resize', () => { if (wahl) { cancelAnimationFrame(lauf); netz.classList.remove('laeuft'); ort = wahl; unterwegs = null; setze(punkt(wahl)); } });
  if (ruhig.matches) fertig(); else zaehle(document.getAnimations?.()[0]?.startTime ?? performance.now(), 1);
})();

// Auf dem Telefon nützt eine .dmg nichts: Der Link lässt sich teilen, sonst kopieren, sonst bleibt er ein Link.
(() => {
  const knopf = document.getElementById('mitnehmen');
  if (!knopf) return;
  knopf.addEventListener('click', async (e) => {
    const url = knopf.href;
    if (!navigator.share && !navigator.clipboard) return;
    e.preventDefault();
    try {
      if (navigator.share) { await navigator.share({ title: 'OpenSpider', url }); return; }
      await navigator.clipboard.writeText(url);
      knopf.textContent = 'Link kopiert';
    } catch (fehler) {
      if (fehler.name !== 'AbortError') location.href = url;
    }
  });
})();
