// Das Netz auf der Startseite: Uhr, Wiederholung, und die Spinne läuft auf den echten Fäden zur gewählten Seite.
// Ohne dieses Skript steht das Netz vollständig da, und jede Adresse ist ein Link.
(() => {
  const netz = document.getElementById('netz');
  if (!netz) return;
  const auftakt = netz.closest('.auftakt'), akte = document.getElementById('akte');
  const inhalt = akte.querySelector('.akte-inhalt'), anfang = inhalt.innerHTML;
  const spinne = netz.querySelector('.spinne'), pupillen = netz.querySelector('.pupillen');
  const svg = netz.querySelector('.faeden'), wege = [...netz.querySelectorAll('.wege path')];
  const ruhig = matchMedia('(prefers-reduced-motion: reduce)'), schmal = matchMedia('(max-width: 899px)');
  const DAUER = 2939;
  const EN = document.documentElement.lang === 'en';
  const sekunden = (ms) => (ms / 1000).toFixed(2).replace('.', EN ? '.' : ',');
  const T = EN ? {
    hilfe: 'Use the arrow keys to move through the web and Enter to choose an address.', url: 'URL details', serp: 'Search result',
    fakten: (k) => `Status ${k.status} in ${k.zeit} ms${k.woerter ? `, ${k.woerter} words` : ''}. ${k.von ? `Found on ${k.von === '/' ? 'the German home page' : k.von}.` : 'This is where the crawl started.'}`,
  } : {
    hilfe: 'Mit den Pfeiltasten wanderst du durch das Netz, mit Enter wählst du eine Adresse.', url: 'URL-Details', serp: 'Suchergebnis',
    fakten: (k) => `Status ${k.status} in ${k.zeit} ms${k.woerter ? `, ${k.woerter} Wörter` : ''}. ${k.von ? `Gefunden auf ${k.von === '/' ? 'der Startseite' : k.von}.` : 'Hier fing der Crawl an.'}`,
  };
  const oeffnen = document.getElementById('oeffnen'), inapp = document.getElementById('inapp'), stil = (e, n) => +getComputedStyle(e).getPropertyValue(n);
  const fenster = document.getElementById('fenster'), bild = fenster.querySelector('img');
  const knoten = new Map();
  let wahl = null, lauf = 0, uhrLauf = 0;
  auftakt.classList.add('zaehlt');
  // Sofort auf null: Bis zum ersten Bild der Uhr stünde sonst kurz der Endstand da.
  if (!ruhig.matches) { document.getElementById('uhr').textContent = sekunden(0); document.getElementById('zahl').textContent = '0'; }

  // Aus den Links werden Schalter: Auswählen zeigt die Akte, der Link zur Seite steht darin.
  // Das ganze Netz ist ein Tab-Stopp, darin wandern die Pfeiltasten.
  let i = 0;
  for (const li of netz.querySelectorAll('.knoten li:not(.rest)')) {
    const link = li.firstElementChild, knopf = document.createElement('button');
    knopf.type = 'button';
    knopf.tabIndex = -1;
    knopf.innerHTML = link.innerHTML;
    knopf.setAttribute('aria-pressed', 'false');
    const k = { li, knopf, href: link.getAttribute('href'), ...link.dataset,
      // Erst beim Benutzen lesen: Safari startet das Skript, bevor die Stylesheets da sind.
      get x() { return stil(li, '--x'); }, get y() { return stil(li, '--y'); }, get zeit() { return stil(li, '--m'); } };
    if (k.app) { k.app = JSON.parse(k.app); li.classList.add('mit-app'); }
    if (k.von) k.faden = wege[i++];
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
  hilfe.textContent = T.hilfe;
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
    // Im Netz zählt, was in Pfeilrichtung am nächsten liegt; Abweichung zur Seite wiegt doppelt. Von einer Seite geht es
    // zuerst zu Seiten und erst danach zu Dateien, von einer Datei zu den Dateien daneben. So bleibt jede Adresse erreichbar.
    const [dx, dy] = RICHTUNG[taste];
    const naechste = (menge) => {
      let best, wert = Infinity;
      for (const n of menge) {
        const x = n.x - k.x, y = n.y - k.y, vor = x * dx + y * dy, quer = Math.abs(x * dy) + Math.abs(y * dx);
        if (vor > 0.5 && quer <= vor * 1.8 && vor + 2 * quer < wert) { wert = vor + 2 * quer; best = n; }
      }
      return best;
    };
    return naechste(alle.filter((n) => !n.title === !k.title)) ?? naechste(alle);
  }
  document.getElementById('knoten').addEventListener('keydown', (e) => {
    if (!(e.key in RICHTUNG) && e.key !== 'Home') return;
    const k = alle.find((n) => n.knopf === e.target);
    if (!k) return;
    e.preventDefault();
    schliesse();
    nachbar(k, e.key)?.knopf.focus();
  });

  // Das Fenster steht über der Textspalte und hängt an einem Faden, der vom gewählten Knoten kommt. Das Netz bleibt frei.
  const wechsel = document.getElementById('wechsel');
  const leine = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  leine.setAttribute('class', 'leine');
  leine.setAttribute('aria-hidden', 'true');
  leine.innerHTML = '<path pathLength="1"/>';
  svg.after(leine);
  let ansicht = '';
  function zeige(k, art) {
    ansicht = art;
    const v = (schmal.matches && k.app.hoch) || k.app[art];
    Object.assign(bild, { width: v.width, height: v.height, alt: v.alt, sizes: schmal.matches ? '100vw' : '620px', srcset: v.srcset });
    wechsel.hidden = !k.app.url || schmal.matches;
    wechsel.textContent = T[art === 'url' ? 'serp' : 'url'];
  }
  // Das Fenster steht über der Akte. Schnitte seine Kante eine Textzeile durch, rückt es hoch, bis sie zwischen zwei Zeilen liegt.
  function rueckeHoch() {
    fenster.style.setProperty('--hoch', '0px');
    const oben = akte.getBoundingClientRect().top + fenster.offsetTop + akte.clientTop, h = fenster.offsetHeight, zeilen = [];
    for (const e of auftakt.querySelectorAll('.auftakt-text h1,.auftakt-text .gross,.auftakt-text .taten')) {
      const r = e.getBoundingClientRect(), n = e.matches('.taten') ? 1 : Math.round(r.height / parseFloat(getComputedStyle(e).lineHeight));
      for (let i = 0; i < n; i++) zeilen.push([r.top + r.height * i / n, r.top + r.height * (i + 1) / n, e.matches('h1')]);
    }
    const frei = (y, nur) => !zeilen.some(([a, b, titel]) => (titel || !nur) && a + 4 < y && y < b - 4);
    const platz = oben - auftakt.getBoundingClientRect().top - 72;
    for (const nur of [false, true]) for (let d = 0; d <= platz; d += 2) if (frei(oben - d, nur) && frei(oben + h - d, nur)) { fenster.style.setProperty('--hoch', `${d}px`); return; }
  }
  function spanne() {
    const s = svg.getBoundingClientRect().width / 1200, n = netz.getBoundingClientRect(), a = akte.getBoundingClientRect();
    // Ohne die Verkleinerung, mit der das Fenster aufklappt.
    const f = { right: a.left + fenster.offsetLeft + fenster.offsetWidth, top: a.top + akte.clientTop + fenster.offsetTop };
    f.bottom = f.top + fenster.offsetHeight;
    const x = wahl.x * s, y = wahl.y * s, fx = f.right - n.left, fy = Math.min(Math.max(y, f.top - n.top + 40), f.bottom - n.top - 40);
    leine.firstChild.setAttribute('d', `M${x} ${y}Q${(x + fx) / 2} ${(y + fy) / 2 + Math.abs(x - fx) * 0.09} ${fx} ${fy}`);
    leine.classList.remove('an'); void leine.getBoundingClientRect(); leine.classList.add('an');
    fenster.style.setProperty('--uy', `${fy - (f.top - n.top)}px`);
  }
  function schliesse(fokus) {
    if (!fenster.open) return;
    fenster.close();
    leine.classList.remove('an');
    if (fokus) wahl?.knopf.focus({ preventScroll: true });
  }
  wechsel.addEventListener('click', () => zeige(wahl, ansicht === 'url' ? 'serp' : 'url'));
  function klappeAuf(k) {
    if (!k.app) { schliesse(); return; }
    zeige(k, 'serp');
    if (schmal.matches) { fenster.showModal(); return; }
    if (!fenster.open) fenster.setAttribute('open', ''); // show() würde den Fokus holen und die Seite verschieben
    rueckeHoch();
    spanne();
  }
  document.getElementById('zu').addEventListener('click', () => schliesse(!schmal.matches));
  fenster.addEventListener('click', (e) => { if (e.target === fenster) schliesse(); });
  // Am Dokument, weil Safari nach einem Mausklick keinem Knopf den Fokus gibt.
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && fenster.open && !schmal.matches) schliesse(true); });
  document.addEventListener('pointerdown', (e) => { if (!schmal.matches && !fenster.contains(e.target) && !e.target.closest('.knoten button,#inapp')) schliesse(); });
  inapp.addEventListener('click', () => klappeAuf(wahl));

  const wurzel = knoten.get('/');
  // Alles, was eine Antwort bekam: eigene Adressen und die Fäden nach draußen.
  const antworten = [...[...knoten.values()].map((k) => k.li), ...wege.filter((w) => w.matches('.fort'))];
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
    teile.push(zeile(T.fakten(k)));
    if (k.befund) teile.push(zeile(k.befund, 'befundzeile'));
    oeffnen.hidden = !k.title || k === wurzel;
    oeffnen.href = k.href;
    inapp.hidden = !k.app;
    stopp(k);
    inhalt.replaceChildren(...teile);
    akte.classList.add('gewaehlt');
    spinne.classList.toggle('fern', k !== wurzel);
    laufe(k);
  }

  function fertig() {
    cancelAnimationFrame(uhrLauf);
    auftakt.classList.add('steht');
    const uhr = document.getElementById('uhr');
    if (uhr) { uhr.textContent = sekunden(DAUER); document.getElementById('zahl').textContent = antworten.length; }
  }
  function crawle(faktor) {
    cancelAnimationFrame(uhrLauf); cancelAnimationFrame(lauf);
    wahl?.knopf.setAttribute('aria-pressed', 'false');
    for (const w of wege) w.classList.remove('an');
    wahl = null; ort = wurzel; unterwegs = null; setze([0, 0]);
    netz.classList.remove('laeuft'); pupillen.style.transform = '';
    inhalt.innerHTML = anfang; akte.classList.remove('gewaehlt'); oeffnen.hidden = true; inapp.hidden = true; schliesse(); spinne.classList.remove('fern');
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
    let wann;
    const tick = (t) => {
      wann ??= antworten.map((e) => stil(e, '--t') + stil(e, '--m'));
      const ms = Math.max(0, t - t0) / faktor;
      if (ms >= DAUER) { fertig(); inhalt.setAttribute('aria-live', 'polite'); return; }
      uhr.textContent = sekunden(ms);
      zahl.textContent = wann.filter((a) => a <= ms).length;
      uhrLauf = requestAnimationFrame(tick);
    };
    uhrLauf = requestAnimationFrame(tick);
  }

  const taten = akte.querySelector('.akte-taten');
  taten.hidden = false;
  if (ruhig.matches) for (const id of ['nochmal', 'zeitlupe']) document.getElementById(id).hidden = true;
  document.getElementById('nochmal').addEventListener('click', () => crawle(1));
  document.getElementById('zeitlupe').addEventListener('click', () => crawle(10));
  addEventListener('resize', () => { schliesse(); if (wahl) { cancelAnimationFrame(lauf); netz.classList.remove('laeuft'); ort = wahl; unterwegs = null; setze(punkt(wahl)); } });
  if (ruhig.matches) fertig(); else uhrLauf = requestAnimationFrame(() => zaehle(document.getAnimations?.()[0]?.startTime ?? performance.now(), 1));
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
      knopf.textContent = document.documentElement.lang === 'en' ? 'Link copied' : 'Link kopiert';
    } catch (fehler) {
      if (fehler.name !== 'AbortError') location.href = url;
    }
  });
})();
