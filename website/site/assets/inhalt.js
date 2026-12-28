// Verzeichnis der langen Seiten: markiert den Abschnitt, der gerade gelesen wird. Auf dem Telefon wird es eine Leiste,
// die mitläuft und aufklappt. Bei den Neuigkeiten öffnet eine Sprungmarke die eingeklappte Version. Ohne Skript bleibt alles eine Linkliste.
(() => {
  const oeffne = () => {
    const ziel = location.hash.length > 1 && document.getElementById(decodeURIComponent(location.hash.slice(1)));
    const zu = ziel && (ziel.querySelector(':scope > details:not([open])') || ziel.closest('details:not([open])'));
    if (zu) { zu.open = true; ziel.scrollIntoView(); }
  };
  addEventListener('hashchange', oeffne);
  oeffne();

  const nav = document.querySelector('.inhalt');
  if (!nav) return;
  const links = new Map([...nav.querySelectorAll('a[href^="#"]')].map(a => [a.getAttribute('href').slice(1), a]));
  const teile = [...links.keys()].map(id => document.getElementById(id)).filter(Boolean);
  const liste = nav.querySelector('ul'), knopf = document.createElement('button'), ort = document.createElement('span');
  liste.id = 'inhalt-liste';
  knopf.type = 'button';
  knopf.textContent = nav.getAttribute('aria-label');
  knopf.setAttribute('aria-controls', liste.id);
  ort.setAttribute('aria-hidden', 'true');
  knopf.append(ort);
  nav.prepend(knopf);
  nav.classList.add('leiste');
  const klappe = (auf, fokus) => { knopf.setAttribute('aria-expanded', auf); if (fokus) knopf.focus(); };
  klappe(false);
  const offen = () => knopf.getAttribute('aria-expanded') === 'true';
  knopf.addEventListener('click', () => klappe(!offen()));
  liste.addEventListener('click', e => { if (e.target.closest('a')) klappe(false); });
  nav.addEventListener('focusout', e => { if (offen() && e.relatedTarget && !nav.contains(e.relatedTarget)) klappe(false); });
  addEventListener('keydown', e => { if (e.key === 'Escape' && offen()) klappe(false, true); });
  addEventListener('pointerdown', e => { if (offen() && !nav.contains(e.target)) klappe(false); });

  if (!teile.length) return;
  let da;
  const messen = () => {
    da = 0;
    const oben = innerHeight * .3;
    const jetzt = teile.filter(t => t.getBoundingClientRect().top < oben).pop();
    for (const [id, a] of links) {
      if (jetzt && jetzt.id === id) a.setAttribute('aria-current', 'location');
      else a.removeAttribute('aria-current');
    }
    ort.textContent = jetzt ? links.get(jetzt.id).textContent : '';
  };
  addEventListener('scroll', () => { da = da || requestAnimationFrame(messen); }, {passive: true});
  messen();
})();
