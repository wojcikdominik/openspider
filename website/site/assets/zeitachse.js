// Die Zeitachse auf /enterprise/: zwei Schieberegler wählen zwei Monate, der Satz darunter nennt den Unterschied.
// Ohne Skript stehen Dezember und Dezember fest nebeneinander.
(() => {
  const EN = document.documentElement.lang === 'en';
  const T = EN ? {
    befunde: 'findings', gleich: (m, n) => `${m}: ${n} findings. Move a handle to compare.`, gegen: 'against', weniger: (n) => `${n} fewer findings`, mehr: (n) => `${n} more findings`, keine: 'the same number of findings',
    art: (a, n, w) => `Biggest change: ${a}, ${w < 0 ? 'down' : 'up'} ${n}.`,
  } : {
    befunde: 'Befunde', gleich: (m, n) => `${m}: ${n} Befunde. Zieh einen Griff weiter, um zu vergleichen.`, gegen: 'gegen', weniger: (n) => `${n} Befunde weniger`, mehr: (n) => `${n} Befunde mehr`, keine: 'gleich viele Befunde',
    art: (a, n, w) => `Am stärksten geändert: ${a}, ${w < 0 ? 'minus' : 'plus'} ${n}.`,
  };
  const achse = document.getElementById('zeitachse');
  if (!achse) return;
  const saeulen = [...achse.querySelectorAll('.saeule')], griffe = [...achse.querySelectorAll('input')];
  const satz = document.getElementById('unterschied'), feld = achse.querySelector('.schiene');
  const zahl = (n) => n.toLocaleString(EN ? 'en-GB' : 'de-DE');
  const daten = saeulen.map((s) => ({ name: s.dataset.monat, summe: +s.dataset.summe, arten: JSON.parse(s.dataset.arten) }));
  const text = document.createElement('span');
  function zeige() {
    const [a, b] = griffe.map((g) => +g.value).sort((x, y) => x - y), von = daten[a], bis = daten[b];
    saeulen.forEach((s, i) => { s.classList.toggle('gewaehlt', i === a || i === b); s.classList.toggle('dazwischen', i > a && i < b); });
    griffe.forEach((g) => g.setAttribute('aria-valuetext', `${daten[g.value].name}, ${zahl(daten[g.value].summe)} ${T.befunde}`));
    const d = bis.summe - von.summe;
    if (a === b) { satz.textContent = T.gleich(von.name, zahl(von.summe)); return; }
    // Der größte Posten in Richtung der Gesamtänderung erklärt den Unterschied.
    const [art, wert] = Object.keys(bis.arten).map((k) => [k, bis.arten[k] - von.arten[k]]).sort((x, y) => (y[1] - x[1]) * Math.sign(d || 1))[0];
    satz.textContent = `${bis.name} ${T.gegen} ${von.name}: ${d ? (d < 0 ? T.weniger : T.mehr)(zahl(Math.abs(d))) : T.keine}. `;
    text.textContent = T.art(art, zahl(Math.abs(wert)), wert);
    satz.append(text);
  }
  for (const g of griffe) g.addEventListener('input', zeige);
  // Tippen auf eine Säule holt den näheren Griff dorthin.
  saeulen.forEach((s, i) => s.addEventListener('click', () => {
    const g = griffe.reduce((x, y) => (Math.abs(y.value - i) < Math.abs(x.value - i) ? y : x));
    g.value = i; zeige();
  }));
  feld.hidden = false;
  zeige();
})();
