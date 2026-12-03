// Release-Check aus 08 AI-025 (Aktualität von Standardmodellen und Preistabelle): Der Release-Lauf bricht ab, wenn ein
// Standardmodell (resources/ai/task-defaults.json, AI-011) oder ein verwendeter Preiseintrag (resources/ai/pricing.json,
// AI-010) ein Prüfdatum `verified_at` hat, das am Tag des Laufs älter als 120 Tage ist. Die Meldung nennt Datei, Eintrag
// und Prüfdatum. 120 Tage → kein Abbruch, 121 → Abbruch.
//
// „Verwendet“ ist ein Preiseintrag, dessen Tripel (Anbieter, Modell, Endpunkt) als Modell oder Ersatz einer Aufgabe in
// task-defaults.json steht. Das Prüfdatum der Standardmodelle ist das `verified_at` von task-defaults.json; ein
// Preiseintrag ohne eigenes `verified_at` erbt das der Tabelle. Fehlt ein Prüfdatum ganz, bricht der Lauf ebenfalls ab
// (das Alter ist nicht belegt). Ein Prüfdatum in der Zukunft ergibt nur eine Warnung (AI-025 legt dazu nichts fest).
//
// Aufruf (prepare-Job von .github/workflows/release.yml):
//   node scripts/release/ai-data-age.mjs [--today YYYY-MM-DD] [--defaults <datei>] [--pricing <datei>]
// Feste Testuhr: `--today` oder Umgebungsvariable AI_DATA_AGE_TODAY; ohne beides gilt der heutige Tag (UTC).
// Pfade relativ zur Repository-Wurzel.
import { appendFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { DEFAULTS_FILE, MAX_AGE_DAYS, PRICING_FILE, ROOT, defaultModelRefs, formatDay, parseDay, priceIndex, readJson, refKey, resolveToday } from '../ai/catalog-data.mjs';

/**
 * Prüft die Prüfdaten. Ergebnis: `problems` (führen zum Abbruch) und `warnings`, je mit `file`, `entry`, `verifiedAt`.
 * `today` sind Tage seit 1970-01-01 (UTC).
 */
export function dataAgeProblems({ defaults, defaultsFile = DEFAULTS_FILE, pricing, pricingFile = PRICING_FILE, today, maxAgeDays = MAX_AGE_DAYS }) {
  const problems = [];
  const warnings = [];
  const check = (file, entry, verifiedAt) => {
    const day = parseDay(verifiedAt);
    if (day === null) {
      problems.push({ file, entry, verifiedAt: verifiedAt ?? null, message: `${file}: ${entry} – Prüfdatum fehlt oder ist ungültig (${JSON.stringify(verifiedAt ?? null)})` });
      return;
    }
    const age = today - day;
    if (age > maxAgeDays) {
      problems.push({ file, entry, verifiedAt, age, message: `${file}: ${entry} – Prüfdatum ${verifiedAt} ist ${age} Tage alt (höchstens ${maxAgeDays} Tage, Prüftag ${formatDay(today)})` });
    } else if (age < 0) {
      warnings.push({ file, entry, verifiedAt, age, message: `${file}: ${entry} – Prüfdatum ${verifiedAt} liegt nach dem Prüftag ${formatDay(today)}` });
    }
  };
  const refs = defaultModelRefs(defaults);
  for (const ref of refs) check(defaultsFile, `Standardmodell ${refKey(ref)} (${ref.where.join(', ')})`, defaults.verified_at);
  const prices = priceIndex(pricing);
  for (const ref of refs) {
    const entry = prices.get(refKey(ref));
    if (entry) check(pricingFile, `Preiseintrag ${refKey(ref)}`, entry.verified_at ?? pricing.verified_at);
  }
  return { problems, warnings, checked: refs.length };
}

function main(argv, env) {
  const { values } = parseArgs({ args: argv, options: { today: { type: 'string' }, defaults: { type: 'string' }, pricing: { type: 'string' } } });
  const today = resolveToday(values.today ?? env.AI_DATA_AGE_TODAY);
  const defaultsFile = values.defaults ?? DEFAULTS_FILE;
  const pricingFile = values.pricing ?? PRICING_FILE;
  const result = dataAgeProblems({ defaults: readJson(ROOT, defaultsFile), defaultsFile, pricing: readJson(ROOT, pricingFile), pricingFile, today });
  for (const warning of result.warnings) {
    console.log(env.GITHUB_ACTIONS === 'true' ? `::warning title=Prüfdatum KI-Daten::${warning.message}` : `Warnung: ${warning.message}`);
  }
  if (result.problems.length > 0) {
    const error = new Error(`Prüfdatum der KI-Daten älter als ${MAX_AGE_DAYS} Tage oder fehlend (AI-025):\n${result.problems.map(p => `  ${p.message}`).join('\n')}`);
    error.problems = result.problems;
    throw error;
  }
  console.log(`Prüfdatum der KI-Daten: ${result.checked} Standardmodelle und ihre Preiseinträge höchstens ${MAX_AGE_DAYS} Tage alt (Prüftag ${formatDay(today)}).`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2), process.env);
  } catch (error) {
    // Klare Meldung statt Stacktrace; in GitHub Actions als Annotation und in der Zusammenfassung des Laufs.
    console.error(error.message);
    if (process.env.GITHUB_ACTIONS === 'true') {
      for (const problem of error.problems ?? [{ message: error.message }]) console.log(`::error title=Prüfdatum KI-Daten::${problem.message}`);
    }
    if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\n**Prüfdatum KI-Daten (AI-025):**\n\n\`\`\`\n${error.message}\n\`\`\`\n`);
    process.exitCode = 1;
  }
}
