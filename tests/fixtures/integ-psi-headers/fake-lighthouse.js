#!/usr/bin/env node
// Ersatz-Lighthouse der unabhängigen Abnahme zu INTEG-132, Nachtrag 28.12.2026 (eigene Header nur mit Erlaubnis).
// Kein Netzwerk, kein Chrome. Hält je Lauf eine JSON-Zeile in `runs.log` neben dieser Datei fest:
//   url, args, file (Pfad der Header-Datei), headers (Inhalt, Namen klein), leaks (Dateien im Ordner aus `scan.txt`,
//   die das Geheimnis aus `scan.txt` enthalten; Zeile 1 Ordner, Zeile 2 Geheimnis).
// Verhalten nach URL: „errored“ → runtimeError, „absturz“ → Ende mit Code 1 ohne Bericht, „haengt“ → endet nie,
// „geschuetzt“ → nur mit Authorization-Header ein Ergebnis.
"use strict";
const fs = require("fs");
const path = require("path");

const VERSION = "12.4.1";
const args = process.argv.slice(2);
if (args.includes("--version")) {
  process.stdout.write(VERSION + "\n");
  process.exit(0);
}

function option(name) {
  const joined = args.find((a) => a.startsWith(name + "="));
  if (joined !== undefined) return joined.slice(name.length + 1);
  const at = args.indexOf(name);
  return at < 0 ? undefined : args[at + 1];
}

function scan(dir, secret, found) {
  let entries = [];
  try {
    entries = fs.readdirSync(dir, { withFileTypes: true });
  } catch {
    return found;
  }
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) scan(full, secret, found);
    else {
      try {
        if (fs.readFileSync(full).includes(secret)) found.push(full);
      } catch {
        // verschwunden oder gesperrt
      }
    }
  }
  return found;
}

const url = args.find((a) => /^https?:\/\//.test(a)) || "";
const extra = option("--extra-headers");
let file = null;
let headers = null;
if (extra !== undefined) {
  let text = extra;
  if (!extra.trimStart().startsWith("{")) {
    file = path.resolve(extra);
    text = fs.readFileSync(file, "utf8");
  }
  headers = {};
  for (const [name, value] of Object.entries(JSON.parse(text))) headers[name.toLowerCase()] = value;
}
let leaks = [];
const scanFile = path.join(__dirname, "scan.txt");
if (fs.existsSync(scanFile)) {
  const [dir, secret] = fs.readFileSync(scanFile, "utf8").split("\n");
  leaks = scan(dir, secret, []);
}
fs.appendFileSync(path.join(__dirname, "runs.log"), JSON.stringify({ url, args, file, headers, leaks }) + "\n");

if (url.includes("haengt")) {
  setInterval(() => {}, 1000);
} else if (url.includes("absturz")) {
  process.stderr.write("Ersatz-Lighthouse: Absturz\n");
  process.exit(1);
} else {
  const report = {
    lighthouseVersion: VERSION,
    requestedUrl: url,
    finalUrl: url,
    fetchTime: "2026-12-28T12:00:00.000Z",
    categories: { performance: { id: "performance", score: 0.97 } },
    audits: {},
  };
  if (url.includes("errored") || (url.includes("geschuetzt") && !(headers && headers.authorization))) {
    report.runtimeError = { code: "ERRORED_DOCUMENT_REQUEST", message: "The page could not be loaded (status code 401)." };
    delete report.categories;
  }
  fs.writeFileSync(option("--output-path"), JSON.stringify(report));
}
