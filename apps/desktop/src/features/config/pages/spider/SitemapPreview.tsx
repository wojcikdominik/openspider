// Vorschau zu „Diese Sitemaps crawlen“ (CRAWL-148): je relativer Zeile die Adresse, die der Crawl abrufen wird.
import { useT } from "../../../../i18n";
import { normalizeInput, useHeader } from "../../../header/model";
import { useConfig } from "../../frame/context";

/** Relative Zeilen mit der gegen die Start-URL aufgelösten Adresse; absolute und unlesbare Zeilen entfallen. */
export function resolveSitemaps(entries: readonly string[], startUrl: string | null): { entry: string; url: string }[] {
  if (!startUrl) return [];
  return entries.flatMap((raw) => {
    const entry = raw.trim();
    if (!entry || URL.canParse(entry) || !URL.canParse(entry, startUrl)) return [];
    const url = new URL(entry, startUrl);
    return ["http:", "https:"].includes(url.protocol) ? [{ entry, url: url.href }] : [];
  });
}

export function SitemapPreview() {
  const t = useT();
  const { draft } = useConfig();
  const startUrl = useHeader((s) => (s.mode === "spider" ? normalizeInput(s.url) : null));
  const rows = resolveSitemaps(draft.get<string[] | undefined>("sitemaps.urls") ?? [], startUrl);
  if (rows.length === 0) return null;
  return (
    <div className="os-hint" data-testid="sitemap-preview">
      <p>{t("config-sitemaps-preview")}</p>
      <ul>
        {rows.map((r, i) => (
          <li key={i}>
            {r.entry} → {r.url}
          </li>
        ))}
      </ul>
    </div>
  );
}
