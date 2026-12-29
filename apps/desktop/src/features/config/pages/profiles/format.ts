// Format einer Profildatei nach ihrer Endung (OUT-288): `.json` = JSON, sonst TOML – dieselbe Regel wie im Kern.
export type ProfileFormat = "toml" | "json";

export const formatOfPath = (path: string): ProfileFormat => (/\.json$/i.test(path.trim()) ? "json" : "toml");

/** Pfad mit der Endung des gewählten Formats; ein leerer Pfad bleibt leer. */
export function withFormat(path: string, format: ProfileFormat): string {
  const p = path.trim();
  if (p === "" || formatOfPath(p) === format) return p;
  if (format === "json") return `${p.replace(/\.osconfig$/i, "")}.osconfig.json`;
  return `${p.replace(/(\.osconfig)?\.json$/i, "")}.osconfig`;
}
