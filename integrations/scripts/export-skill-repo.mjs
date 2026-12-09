// Builds the content of the public skill repository (AGENT-041, Nachtrag 09.12.2026):
// the portable skill without its evals, the repository README, marketplace manifest,
// examples and the license. Writes only into the given output directory.
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { files, root } from './sync-skill.mjs';

export function exportSkillRepo(output, base = root) {
  const repo = resolve(base, '..');
  const target = resolve(output);
  const inside = relative(repo, target);
  // Never write into the working tree except below target/.
  // On Windows a target on another drive yields an absolute relative path: outside as well.
  const outside = inside === '..' || inside.startsWith('..' + sep) || isAbsolute(inside);
  if (!outside && inside.split(sep)[0] !== 'target') {
    throw new Error(`Output must lie outside the repository or below target/: ${target}`);
  }
  // Managed paths are rebuilt from scratch so files deleted in the source do not linger in
  // an existing checkout; everything else in the target (such as .git) stays untouched.
  for (const managed of ['skills', 'examples', 'assets', '.claude-plugin', 'README.md', 'LICENSE']) {
    rmSync(join(target, managed), { recursive: true, force: true });
  }
  const copy = (from, to) => {
    mkdirSync(dirname(join(target, to)), { recursive: true });
    cpSync(from, join(target, to));
  };
  const skill = join(base, 'skills/openspider');
  for (const file of files(skill)) {
    const path = relative(skill, file);
    if (path.split(sep)[0] !== 'evals') copy(file, join('skills/openspider', path));
  }
  const template = join(base, 'skill-repo');
  for (const file of files(template)) copy(file, relative(template, file));
  copy(join(repo, 'LICENSE'), 'LICENSE');
  // Images the README shows; same files as in the main README.
  copy(join(repo, 'assets/brand/openspider-mark.svg'), 'assets/openspider-mark.svg');
  copy(join(repo, 'assets/screenshots/hero-light-dark.jpg'), 'assets/hero-light-dark.jpg');
  return files(target).map((file) => relative(target, file).split(sep).join('/')).filter((path) => !path.startsWith('.git/')).sort();
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const output = process.argv[2] ?? resolve(root, '../target/integrations/skill-repo');
  console.log(exportSkillRepo(output).join('\n'));
}
