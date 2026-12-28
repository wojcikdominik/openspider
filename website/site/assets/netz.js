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
  const oeffnen = document.getElementById('oeffnen'), stil = (e, n) => +e.style.getPropertyValue(n);
  const knoten = new Map();
  let wahl = null, lauf = 0, uhrLauf = 0;

  // Aus den Links werden Schalter: Auswählen zeigt die Akte, der Link zur Seite steht darin.
  let i = 0;
  for (const li of netz.querySelectorAll('.knoten li:not(.rest)')) {
    const link = li.firstElementChild, knopf = document.createElement('button');
    knopf.type = 'button';
    knopf.innerHTML = link.innerHTML;
    knopf.setAttribute('aria-pressed', 'false');
    const k = { li, knopf, href: link.getAttribute('href'), ...link.dataset, x: stil(li, '--x'), y: stil(li, '--y') };
    if (k.von) k.faden = wege[i++];
    k.zeit = stil(li, '--m');
    link.replaceWith(knopf);
    knoten.set(k.pfad, k);
    let warten;
    li.addEventListener('pointerenter', (e) => { if (e.pointerType === 'mouse' && !schmal.matches) warten = setTimeout(waehle, 90, k); });
    li.addEventListener('pointerleave', () => clearTimeout(warten));
    knopf.addEventListener('focus', () => { if (knopf.matches(':focus-visible')) waehle(k); });
    knopf.addEventListener('click', () => waehle(k));
  }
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
    return [k === wurzel ? 0 : 30 * +k.li.style.getPropertyValue('--d'), k.li.offsetTop];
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
    inhalt.innerHTML = anfang; oeffnen.hidden = true; spinne.classList.remove('fern');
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
  if (ruhig.matches) for (const b of taten.querySelectorAll('button')) b.hidden = true;
  document.getElementById('nochmal').addEventListener('click', () => crawle(1));
  document.getElementById('zeitlupe').addEventListener('click', () => crawle(10));
  addEventListener('resize', () => { if (wahl) { cancelAnimationFrame(lauf); netz.classList.remove('laeuft'); ort = wahl; unterwegs = null; setze(punkt(wahl)); } });
  // Auf dem Telefon liegt der Faden unter dem Text: Der Crawl läuft einmal ab, wenn man dort ankommt.
  if (schmal.matches && !ruhig.matches && 'IntersectionObserver' in window) {
    const blick = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting) return;
      blick.disconnect();
      if (!wahl && !netz.contains(document.activeElement)) crawle(1);
    }, { rootMargin: '0px 0px -45% 0px' });
    blick.observe(netz);
  }
  if (ruhig.matches) fertig(); else zaehle(document.getAnimations?.()[0]?.startTime ?? performance.now(), 1);
})();
