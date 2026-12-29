---
title: Was die KI von deinem Crawl zu sehen bekommt
description: Welche Felder OpenSpider an einen KI-Anbieter schickt, was es vorher schwärzt und warum unser eigenes Impressum die Lücke zeigt.
date: 2026-12-28
slug: was-die-ki-von-deinem-crawl-sieht
---

In unserem Impressum steht die E-Mail-Adresse mit einem „[at]“ in der Mitte und einem „[punkt]“ vor dem „de“. Das soll Programme abhalten, die Adressen für Spam einsammeln. Es hält auch OpenSpider ab: Bevor Text an einen KI-Anbieter geht, ersetzt es E-Mail-Adressen durch einen Platzhalter. Dafür sucht es ein @, und unser Impressum hat keins. Die Telefonnummer direkt daneben wird geschwärzt, die Mailadresse geht durch.

Wer seine Adresse vor Spam versteckt, versteckt sie also auch vor der Schwärzung. Ein Sprachmodell liest „[at]“ dagegen mühelos.

Dieser Artikel beschreibt, was Version 1.1.4 verschickt, was sie vorher entfernt und was sie übersieht.

## Fünf Felder statt einer Website

An einen KI-Anbieter geht nie der ganze Crawl. Du aktivierst einzelne Fragen, und jede Frage nennt die Felder, die sie braucht. „AI Soft 404“ zum Beispiel prüft, ob eine Seite in Wahrheit eine Fehlerseite ist. Dafür gehen je Seite hinaus:

- die Adresse
- der Title
- die H1
- die Zahl der Wörter
- der Seitentext, höchstens 3.000 Zeichen

„AI Title Matches Content“ kommt mit Title, H1 und Seitentext aus und erfährt nicht einmal die Adresse. Für Vorschläge zu Title und Meta Description sind es mehr Felder, etwa die bisherige Description und die Sprache der Seite. HTML-Quelltext, Cookies und Antwort-Header kommen in der Liste möglicher Felder nicht vor.

Nach der Installation ist keine Frage aktiv.

## Die Zustimmung hängt an den Feldern

Bevor zum ersten Mal etwas hinausgeht, zeigt OpenSpider den Dialog „Datenfluss bestätigen“: welcher Anbieter, welches Modell, welcher Host und welche Felder. Ohne „Bestätigen“ bleibt alles auf dem Rechner, und die Einträge warten.

Deine Zustimmung gilt für genau diese Kombination aus Anbieter, Aufgabe und Feldern. Aktivierst du später eine Frage, die für dieselbe Aufgabe ein weiteres Feld braucht, fragt OpenSpider erneut und markiert, was neu ist. Unter Einstellungen → KI → „KI-Datenfluss“ steht die ganze Übersicht. Du kannst sie als CSV speichern, falls jemand im Haus sie für die Datenschutz-Unterlagen haben will, und die Zustimmung je Anbieter widerrufen.

## Was geschwärzt wird

Die Schwärzung ist ab Werk an und läuft auf deinem Rechner. Sie kennt drei Dinge:

| Im Text | Beim Anbieter |
|---|---|
| E-Mail-Adresse mit @ | `[EMAIL]` |
| Telefonnummer, die mit 0, + oder einer Klammer beginnt | `[PHONE]` |
| IBAN mit gültiger Prüfziffer | `[IBAN]` |

Die Prüfziffer verhindert, dass eine Artikelnummer als Bankverbindung durchgeht. Das KI-Protokoll zählt mit, wie viele Stellen je Anfrage ersetzt wurden.

## Was sie übersieht

Namen. „Ansprechpartnerin ist Erika Mustermann“ kommt genau so beim Modell an, ebenso eine Postanschrift. Feste Muster erkennen Formate, und ein Name hat keins.

Auch die Adresse der Seite wird nicht geschwärzt. Steckt in einer URL eine E-Mail-Adresse, etwa als Parameter hinter einem Abmeldelink, geht sie bei jeder Frage mit, die das Feld „Adresse“ sendet. Das ist ein guter Grund, solche URLs vom Crawl auszuschließen. In einer URL hätte die Mailadresse ohnehin nichts verloren.

Gegen die Schreibweise mit „[at]“ hilft ein eigenes Muster. Unter Einstellungen → KI → „Kosten und Datenschutz“ trägst du reguläre Ausdrücke ein, einen je Zeile. Dieser hier erwischt die Form aus unserem Impressum:

```text
(?i)\S+\s*\[at\]\s*\S+(\s*\[punkt\]\s*\S+)*
```

Aus `name [at] example [punkt] de` wird damit `[REDACTED]`. Schreibst du deine Adresse mit runden Klammern, brauchst du ein zweites Muster. Beim Verstecken von Mailadressen sind Menschen erfinderischer als jede Liste, die wir mitliefern könnten.

Die Schwärzung nimmt also die häufigsten Kontaktdaten heraus. Anonym ist der Text danach nicht. Ein Impressum steht ohnehin offen im Netz. Crawlst du ein Intranet, sieh dir vorher im Dialog an, welche Felder hinausgehen, und verlass dich nicht auf die Platzhalter.

## Das Budget wird vorher geprüft

Du zahlst direkt bei deinem Anbieter, mit deinem eigenen Schlüssel. Damit ein Lauf über 40.000 Seiten keine Überraschung wird, hat jeder Crawl ein Budget. Voreingestellt sind 5 US-Dollar.

Vor jeder Anfrage rechnet OpenSpider aus, was sie höchstens kosten dürfte, und reserviert diesen Betrag. Passt er nicht mehr ins Budget, geht die Anfrage nicht hinaus, und die Seite bekommt den Status `Budget exceeded`. Der Crawl selbst läuft weiter. Die Rechnung bleibt eine Schätzung: Kostet eine Antwort doch mehr als reserviert, wird der Mehrbetrag verbucht, und weitere bezahlte Anfragen starten erst wieder, wenn du ein Budget erhöhst.

Für ein Modell, dessen Preis OpenSpider nicht kennt, schickt es gar nichts. Einen Voranschlag siehst du, sobald ein Lauf voraussichtlich mindestens 1 US-Dollar kostet oder mehr als die Hälfte des restlichen Budgets.

## Mit einem Modell auf dem eigenen Rechner

Statt eines Anbieters kannst du Ollama verbinden. Das Modell läuft dann bei dir, die Anfrage geht an `localhost`, kostet nichts und läuft deshalb auch bei einem Budget von 0. Nach deiner Zustimmung fragt OpenSpider trotzdem, und auch die Schwärzung bleibt aktiv.

Zwei Dinge solltest du prüfen. Steht in den Einstellungen die Adresse eines anderen Servers, dann verlässt der Text deinen Rechner in Richtung dieses Servers. Und Ollama bietet neben lokalen Modellen auch Cloud-Modelle an, die laut Ollama-Dokumentation auf dessen eigenen Servern rechnen und sich trotzdem über die lokale Schnittstelle ansprechen lassen. In unserem Datenfluss-Dialog steht dann weiterhin `localhost:11434`, denn dorthin schickt OpenSpider die Anfrage. Was danach kommt, sieht es nicht. Willst du sicher sein, wähle ein Modell, das wirklich auf deiner Platte liegt.

## Der zweite Weg zur KI

Alles bisher gilt für die Anfragen, die OpenSpider selbst stellt. Verbindest du Claude, Codex oder Cursor über MCP mit deinen Crawls, läuft es andersherum: Der Agent liest, was er für deine Frage braucht, auch den Text einer Seite, sofern er im Crawl gespeichert ist. Was er davon an seinen Anbieter weitergibt, bestimmt er. Budget, Datenfluss-Dialog und Schwärzung greifen auf diesem Weg nicht.

Welche Felder genau zu welcher Frage gehören, steht im [KI-Handbuch](/handbuch/ki/). Und wer das alles nicht braucht: Der Schalter „KI“ unter Einstellungen → Allgemein stellt sämtliche KI-Funktionen ab.
