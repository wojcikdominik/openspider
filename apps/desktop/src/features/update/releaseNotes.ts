// OUT-257: the release notes `docs/release/notes/<version>.md`, embedded at build time (one lazy chunk per version, no
// network access), and the choice of the versions the dialog „Neu in OpenSpider“ shows.
export interface ReleaseNote {
  version: string;
  /** Detailed notes, English part first, then `### Deutsch` (see `notes.tsx`). */
  source: string;
}

type Loader = () => Promise<string>;

/** The embedded notes by version; an object so that tests can put fixture notes in its place. */
export const embedded: { loaders: ReadonlyMap<string, Loader> } = {
  loaders: new Map(
    Object.entries(import.meta.glob<string>("../../../../../docs/release/notes/*.md", { query: "?raw", import: "default" }))
      .map(([path, load]): [string, Loader] => [path.slice(path.lastIndexOf("/") + 1, -".md".length), load]),
  ),
};

const UPDATE_OPEN = "<!-- update -->";
const UPDATE_CLOSE = "<!-- /update -->";

/**
 * The detailed notes: the document without the short section for the update dialog (OUT-251, docs/release/release-rhythmus.md),
 * which carries a `### Deutsch` line of its own. Versions before 1.0.0-beta.4 have no such section.
 */
export function detailedNotes(document: string): string {
  const lines = document.replaceAll("\r\n", "\n").split("\n");
  const open = lines.findIndex(line => line.trim() === UPDATE_OPEN);
  const close = lines.findIndex(line => line.trim() === UPDATE_CLOSE);
  return (open >= 0 && close > open ? [...lines.slice(0, open), ...lines.slice(close + 1)] : lines).join("\n").trim();
}

const VERSION = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/;

/** SemVer precedence (pre-releases included, build metadata ignored); `null` if one of the versions is unreadable. */
export function compareVersions(a: string, b: string): number | null {
  const [x, y] = [VERSION.exec(a.trim()), VERSION.exec(b.trim())];
  if (!x || !y) return null;
  for (let i = 1; i <= 3; i++) {
    const d = Number(x[i]) - Number(y[i]);
    if (d !== 0) return Math.sign(d);
  }
  const [p, q] = [x[4]?.split("."), y[4]?.split(".")];
  if (!p || !q) return p ? -1 : q ? 1 : 0;
  for (let i = 0; i < Math.max(p.length, q.length); i++) {
    const [m, n] = [p[i], q[i]];
    if (m === undefined || n === undefined) return m === undefined ? -1 : 1;
    if (m === n) continue;
    const [mNumeric, nNumeric] = [/^\d+$/.test(m), /^\d+$/.test(n)];
    if (mNumeric && nNumeric) return Math.sign(Number(m) - Number(n));
    if (mNumeric !== nNumeric) return mNumeric ? -1 : 1;
    return m < n ? -1 : 1;
  }
  return 0;
}

/**
 * Versions whose notes belong into the dialog, newest first: all embedded ones in (previous, current]; without a known
 * previous version only the current one. Empty if the current version has no notes – then there is no dialog.
 */
export function versionsToShow(available: Iterable<string>, current: string, previous: string | null): string[] {
  const all = [...available];
  if (!all.some(v => compareVersions(v, current) === 0)) return [];
  return all
    .filter(v => {
      const toCurrent = compareVersions(v, current);
      if (previous === null || toCurrent === 0) return toCurrent === 0;
      return toCurrent === -1 && compareVersions(v, previous) === 1;
    })
    .sort((a, b) => compareVersions(b, a) ?? 0);
}

/** Loads the notes to show; versions with an empty document are left out, no notes for the current version gives []. */
export async function releaseNotes(current: string, previous: string | null): Promise<ReleaseNote[]> {
  const versions = versionsToShow(embedded.loaders.keys(), current, previous);
  const notes = await Promise.all(versions.map(async version => ({ version, source: detailedNotes(await embedded.loaders.get(version)!()) })));
  return notes[0]?.source ? notes.filter(note => note.source) : [];
}
