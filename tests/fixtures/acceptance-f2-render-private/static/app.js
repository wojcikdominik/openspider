// Statisch eingebundenes externes Skript (CRAWL-078, /csr.html-artig): setzt eine Marke im Titel,
// fügt eine Überschrift und einen Link ein, die es nur im gerenderten DOM gibt.
f2Mark('static-js');
document.addEventListener('DOMContentLoaded', function () {
  var h = document.createElement('h1');
  h.textContent = 'Aus dem Skript';
  document.body.appendChild(h);
  var a = document.createElement('a');
  a.href = '/from-js.html';
  a.textContent = 'Nur per Skript';
  document.body.appendChild(a);
});
