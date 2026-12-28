// Die Spinne läuft beim Scrollen am Faden mit. Sie misst die Linien, die auf der Seite zu sehen sind, und bewegt sich nur per transform.
// Ohne Skript oder bei reduzierter Bewegung hängt sie am Ende der Seite.
(() => {
  const ende = document.querySelector('.abseilen'), main = document.getElementById('main');
  if (!ende || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const GROSS = 112, netz = document.getElementById('netz');
  const spinne = document.createElement('div');
  spinne.className = 'mitlaeufer';
  spinne.setAttribute('aria-hidden', 'true');
  spinne.append(ende.querySelector('svg').cloneNode(true));
  main.append(spinne);
  ende.classList.add('leer');
  const pupillen = spinne.querySelector('.pupillen');
  let punkte = [], klein = 36, anfang = 36, s = 0, ziel = 0, lauf = 0, vorher = 0, hoehe = 0, weg = 0;

  function messen() {
    const m = main.getBoundingClientRect(), roh = [], breit = innerWidth >= 900;
    const linie = (e, pseudo) => {
      const c = getComputedStyle(e, pseudo), h = parseFloat(c.height);
      if (!h || c.content === 'none' || c.display === 'none') return;
      const r = e.getBoundingClientRect(), x = r.left - m.left + parseFloat(c.left) + 0.75, y = r.top - m.top + parseFloat(c.top);
      roh.push([x, y], [x, y + h]);
    };
    if (netz && breit) linie(netz, '::before');
    for (const e of main.querySelectorAll('.am-faden,.mit-faden,.lot')) linie(e, '::before');
    for (const p of main.querySelectorAll('.bogen path')) {
      const r = p.ownerSVGElement.getBoundingClientRect();
      if (!r.height || getComputedStyle(p).display === 'none') continue;
      const l = p.getTotalLength();
      for (let i = 0; i <= 32; i++) { const q = p.getPointAtLength((l * i) / 32); roh.push([r.left - m.left + (q.x / 100) * r.width, r.top - m.top + (q.y / 100) * r.height]); }
    }
    const letzte = ende.querySelector('svg').getBoundingClientRect();
    roh.push([letzte.left - m.left + letzte.width / 2, letzte.top - m.top + letzte.height / 2]);
    roh.sort((a, b) => a[1] - b[1]);
    punkte = []; weg = 0;
    for (const [x, y] of roh) {
      const v = punkte.at(-1);
      if (v) { const d = Math.hypot(x - v.x, y - v.y); if (d < 0.5) continue; weg += d; }
      punkte.push({ x, y, s: weg });
    }
    klein = Math.max(24, Math.min(36, innerWidth * 0.026));
    anfang = netz && breit ? netz.querySelector('.spinne').offsetWidth : klein;
    hoehe = letzte.width;
    zielen();
    if (s > weg) s = weg;
    setzen(0);
  }
  const zwischen = (feld, wert, nach) => {
    let a = 0, b = punkte.length - 1;
    if (wert <= punkte[0][feld]) return punkte[0][nach];
    if (wert >= punkte[b][feld]) return punkte[b][nach];
    while (b - a > 1) { const c = (a + b) >> 1; if (punkte[c][feld] <= wert) a = c; else b = c; }
    const p = punkte[a], q = punkte[b];
    return p[nach] + ((q[nach] - p[nach]) * (wert - p[feld])) / (q[feld] - p[feld] || 1);
  };
  function zielen() {
    const vh = innerHeight, max = document.documentElement.scrollHeight - vh, oben = main.offsetTop, letzte = punkte.at(-1).y + oben;
    const y = scrollY + vh / 2 + Math.max(0, letzte - max - vh / 2) * (scrollY / (max || 1)) ** 6;
    ziel = zwischen('y', y - oben, 's');
    // Bei großen Sprüngen setzt sie am Rand des Bildschirms wieder ein, statt die ganze Seite abzulaufen.
    s = Math.min(Math.max(s, zwischen('y', scrollY - oben - 60, 's')), zwischen('y', scrollY + vh - oben + 60, 's'));
  }
  function setzen(richtung) {
    const x = zwischen('s', s, 'x'), y = zwischen('s', s, 'y'), rest = Math.min(1, (weg - s) / 220), start = Math.min(1, s / 200);
    const g = rest < 1 ? hoehe + (klein - hoehe) * rest : anfang + (klein - anfang) * start;
    spinne.style.transform = `translate3d(${(x - GROSS / 2).toFixed(2)}px,${(y - GROSS / 2).toFixed(2)}px,0) scale(${(g / GROSS).toFixed(4)})`;
    spinne.classList.toggle('da', s > 1);
    netz?.classList.toggle('verlassen', s > 1 && innerWidth >= 900);
    if (richtung) pupillen.style.transform = `translate(0,${3 * richtung}px)`;
  }
  function schritt(t) {
    const dt = Math.min(50, t - vorher || 16), d = ziel - s;
    vorher = t;
    const zug = Math.sign(d) * Math.min(Math.abs(d) * (1 - Math.exp(-dt / 130)), dt * 4);
    s += zug;
    if (Math.abs(ziel - s) < 0.4) { s = ziel; setzen(0); lauf = 0; spinne.classList.remove('laeuft'); pupillen.style.transform = ''; return; }
    setzen(Math.sign(d));
    lauf = requestAnimationFrame(schritt);
  }
  addEventListener('scroll', () => { zielen(); if (!lauf && Math.abs(ziel - s) > 0.4) { vorher = 0; spinne.classList.add('laeuft'); lauf = requestAnimationFrame(schritt); } }, { passive: true });
  new ResizeObserver(messen).observe(main);
})();
