// Die Zeitachse auf /enterprise/: zwei Schieberegler wählen zwei Monate, der Satz darunter nennt den Unterschied.
// Ohne Skript stehen Dezember und Dezember fest nebeneinander.
(() => {
  const achse = document.getElementById('zeitachse');
  if (!achse) return;
  const saeulen = [...achse.querySelectorAll('.saeule')], griffe = [...achse.querySelectorAll('input')];
  const satz = document.getElementById('unterschied'), feld = achse.querySelector('.schiene');
  const zahl = (n) => n.toLocaleString('de-DE');
  const daten = saeulen.map((s) => ({ name: s.dataset.monat, summe: +s.dataset.summe, arten: JSON.parse(s.dataset.arten) }));
  const text = document.createElement('span');
  function zeige() {
    const [a, b] = griffe.map((g) => +g.value).sort((x, y) => x - y), von = daten[a], bis = daten[b];
    saeulen.forEach((s, i) => { s.classList.toggle('gewaehlt', i === a || i === b); s.classList.toggle('dazwischen', i > a && i < b); });
    griffe.forEach((g) => g.setAttribute('aria-valuetext', `${daten[g.value].name}, ${zahl(daten[g.value].summe)} Befunde`));
    const d = bis.summe - von.summe;
    if (a === b) { satz.textContent = `${von.name}: ${zahl(von.summe)} Befunde. Zieh einen Griff weiter, um zu vergleichen.`; return; }
    // Der größte Posten in Richtung der Gesamtänderung erklärt den Unterschied.
    const [art, wert] = Object.keys(bis.arten).map((k) => [k, bis.arten[k] - von.arten[k]]).sort((x, y) => (y[1] - x[1]) * Math.sign(d || 1))[0];
    satz.textContent = `${bis.name} gegen ${von.name}: ${d ? `${zahl(Math.abs(d))} Befunde ${d < 0 ? 'weniger' : 'mehr'}` : 'gleich viele Befunde'}. `;
    text.textContent = `Am stärksten geändert: ${art}, ${wert < 0 ? 'minus' : 'plus'} ${zahl(Math.abs(wert))}.`;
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
