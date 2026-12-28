// Markiert im Inhaltsverzeichnis den Abschnitt, der gerade gelesen wird. Ohne Skript bleibt es eine Linkliste.
(() => {
  const links = new Map([...document.querySelectorAll('.inhalt a[href^="#"]')].map(a => [a.getAttribute('href').slice(1), a]));
  const teile = [...links.keys()].map(id => document.getElementById(id)).filter(Boolean);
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
  };
  addEventListener('scroll', () => { da = da || requestAnimationFrame(messen); }, {passive: true});
  messen();
})();
