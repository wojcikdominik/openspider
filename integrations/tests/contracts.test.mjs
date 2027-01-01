import assert from 'node:assert/strict';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative, sep } from 'node:path';
import test from 'node:test';
import { checkReferences, checkSchema, checkServerTerms, frontmatter, json, registry, serverTerms, validate } from '../scripts/validate.mjs';
import { files, root, syncSkill } from '../scripts/sync-skill.mjs';
import { report } from '../scripts/eval-report.mjs';
import { run } from '../scripts/process.mjs';

// spec: AGENT-041
test('skill format, references, bundled files, evals and actual registry agree', () => {
  const result = validate();
  assert(result.tasks >= 10);
  assert(result.tools.list_issues === 'read');
});

// spec: AGENT-041
test('format validation rejects invalid YAML, names and missing descriptions', () => {
  for (const text of [
    'name: openspider',
    '---\nname: Bad_Name\ndescription: Audit\n---\nBody',
    '---\nname: openspider\n---\nBody',
    '---\nname: openspider\nname: repeated\ndescription: Audit\n---\nBody',
  ]) assert.throws(() => frontmatter(text, true));
});

// spec: AGENT-041
test('broken references and stale Windows-compatible bundle copies fail validation', (t) => {
  const temp = mkdtempSync(join(tmpdir(), 'openspider-contract-'));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const skill = join(temp, 'skills/openspider');
  cpSync(join(root, 'skills/openspider'), skill, { recursive: true });
  syncSkill(false, temp);
  const file = join(skill, 'SKILL.md');
  writeFileSync(file, readFileSync(file, 'utf8') + '\n[Broken](references/not-there.md)\n');
  assert.throws(() => checkReferences(skill));
  assert.throws(() => syncSkill(true, temp), /Stale bundled skill/);
});

// spec: AGENT-041, AGENT-042
test('a nonexistent tool in skill instructions fails even when the bundle is in sync', (t) => {
  const temp = mkdtempSync(join(tmpdir(), 'openspider-tool-ref-'));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  for (const dir of ['skills', 'claude-plugin', '.claude-plugin']) {
    cpSync(join(root, dir), join(temp, dir), { recursive: true });
  }
  const file = join(temp, 'skills/openspider/SKILL.md');
  writeFileSync(file, readFileSync(file, 'utf8').replace('`list_crawls`', '`invented_tool`'));
  syncSkill(false, temp);
  assert.throws(() => validate(temp), /Unknown tool\/field reference invented_tool/);
});

// spec: AGENT-042
test('plugin manifests reject wrong types, invalid sources and permission overrides', () => {
  const plugin = json(join(root, 'claude-plugin/.claude-plugin/plugin.json'));
  assert.throws(() => checkSchema('plugin', { ...plugin, version: 1 }));
  const market = json(join(root, '.claude-plugin/marketplace.json'));
  market.plugins[0].source = '../outside';
  assert.throws(() => checkSchema('marketplace', market));
  assert.throws(() => checkSchema('mcp', { mcpServers: { openspider: { command: 'node', args: ['--allow', 'cost'] } } }));
});

// spec: AGENT-042
test('binary override preserves arguments, stdout, stderr and nonzero exit status without a shell', async (t) => {
  const temp = mkdtempSync(join(tmpdir(), 'openspider launch space '));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  // Node is a real executable; its mcp argument loads this disposable test program.
  writeFileSync(join(temp, 'mcp'), 'console.log(JSON.stringify({protocol:"test",argument:process.argv[1]})); console.error("diagnostic"); process.exitCode=7;');
  const result = await run(process.execPath, [join(root, 'claude-plugin/scripts/launch.mjs')], {
    cwd: temp,
    env: { ...process.env, OPENSPIDER_BINARY: process.execPath },
  });
  assert.equal(result.code, 7);
  assert.equal(JSON.parse(result.stdout).protocol, 'test');
  assert(JSON.parse(result.stdout).argument.endsWith('mcp'));
  assert.equal(result.stderr.trim(), 'diagnostic');
});

// spec: AGENT-041
test('optional eval report separates success from completion and does not invent results', () => {
  const tasks = json(join(root, 'skills/openspider/evals/tasks.json'));
  assert.equal(report(tasks).success_rate, null);
  const result = report(tasks, [
    { id: tasks[0].id, status: 'pass', evidence: 'fixture transcript A' },
    { id: tasks[1].id, status: 'fail', evidence: 'fixture transcript B: missing source URL' },
    { id: tasks[2].id, status: 'skipped', evidence: 'no agent runner configured' },
  ]);
  assert.equal(result.success_rate, 0.5);
  assert.equal(result.completion_rate, 2 / tasks.length);
  assert.throws(() => report(tasks, [{ id: tasks[0].id, status: 'pass', evidence: '' }]));
  assert.throws(() => report(tasks, [{ id: 'unknown', status: 'pass', evidence: 'x' }]));
});

// spec: AGENT-042
test('plugin skills name only tools and fields the server offers, also with a client prefix', (t) => {
  const temp = mkdtempSync(join(tmpdir(), 'openspider-terms-'));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const tools = registry();
  const terms = serverTerms();
  const file = join(temp, 'SKILL.md');
  writeFileSync(file, 'Use `mcp__plugin_openspider_openspider__list_issues`, `start_url`, `query.tab`, `limits.*`, `limits.max_urls` and `openspider mcp`.\n');
  checkServerTerms(file, tools, terms);
  for (const bad of ['`invented_field`', '`limits.invented_key`', '`mcp__plugin_openspider_openspider__invented_tool`']) {
    writeFileSync(file, `Use ${bad}.\n`);
    assert.throws(() => checkServerTerms(file, tools, terms), /Unknown tool\/field reference/);
  }
});

// spec: AGENT-042
test('an invented field or missing data-not-instructions rule in a task skill fails validation', (t) => {
  for (const [change, error] of [
    [(text) => text.replace('`needs_crawl_analysis`', '`needs_magic_analysis`'), /Unknown tool\/field reference needs_magic_analysis/],
    [(text) => text.replaceAll(/untrusted|instructions?/gi, 'content'), /must treat crawled content as data/],
  ]) {
    const temp = mkdtempSync(join(tmpdir(), 'openspider-task-skill-'));
    t.after(() => rmSync(temp, { recursive: true, force: true }));
    for (const dir of ['skills', 'claude-plugin', '.claude-plugin']) {
      cpSync(join(root, dir), join(temp, dir), { recursive: true });
    }
    const file = join(temp, 'claude-plugin/skills/technical-seo-audit/SKILL.md');
    const before = readFileSync(file, 'utf8');
    const after = change(before);
    assert.notEqual(after, before);
    writeFileSync(file, after);
    assert.throws(() => validate(temp), error);
  }
});

// spec: AGENT-042
test('plugin manifest carries the directory listing links as https URLs', () => {
  const plugin = json(join(root, 'claude-plugin/.claude-plugin/plugin.json'));
  checkSchema('plugin', plugin);
  for (const key of ['repository', 'supportUrl', 'privacyPolicyUrl']) {
    const { [key]: _, ...without } = plugin;
    assert.throws(() => checkSchema('plugin', without), Error, `${key} must be required`);
  }
  assert.throws(() => checkSchema('plugin', { ...plugin, privacyPolicyUrl: 'http://openspider.de/en/privacy/' }));
  assert.throws(() => checkSchema('plugin', { ...plugin, icon: './logo.png' }));
});

// spec: AGENT-042
// Nachtrag 08.12.2026: Bild für den Verzeichniseintrag; die Verzeichnisprüfung verlangt ein quadratisches PNG, 512–2048 px, < 2 MB.
test('plugin folder carries a square PNG icon for the directory listing, identical to the app icon', () => {
  const icon = readFileSync(join(root, 'claude-plugin/.claude-plugin/icon.png'));
  assert.deepEqual([...icon.subarray(0, 8)], [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 'PNG signature');
  assert.equal(icon.subarray(12, 16).toString('latin1'), 'IHDR');
  const [width, height] = [icon.readUInt32BE(16), icon.readUInt32BE(20)];
  assert.equal(width, height, 'square');
  assert.ok(width >= 512 && width <= 2048, `edge ${width}`);
  assert.ok(icon.length < 2 * 1024 * 1024, `size ${icon.length}`);
  assert.ok(icon.equals(readFileSync(join(root, '../assets/brand/app-icon-1024.png'))), 'same bytes as the app icon');
  assert.equal(json(join(root, 'claude-plugin/.claude-plugin/plugin.json')).icon, undefined, 'manifest leaves icon unset');
});

// spec: AGENT-042, UI-004 [M4]
test('AI tools are in the catalog only with the switch on, placeholders never (PLUGIN-N1)', () => {
  const off = registry();
  const on = registry(undefined, { preview: true });
  assert.equal(Object.keys(off).length, 18);
  assert.equal(Object.keys(on).length, 22);
  for (const name of ['run_decisions', 'suggest_metadata', 'redirect_mapping', 'internal_link_suggestions']) {
    assert.equal(on[name], 'cost', name);
    assert(!(name in off), name);
  }
  assert.equal(on.fetch_link_metrics, 'cost');
});

// spec: AGENT-041 (Nachtrag 09.12.2026)
test('skill repository export ships skill, README, marketplace and license, without evals', async (t) => {
  const { exportSkillRepo } = await import('../scripts/export-skill-repo.mjs');
  const temp = mkdtempSync(join(tmpdir(), 'openspider-skill-repo-'));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const shipped = exportSkillRepo(temp);
  for (const path of ['LICENSE', 'README.md', '.claude-plugin/marketplace.json', 'skills/openspider/SKILL.md',
    'skills/openspider/references/audit-report.md', 'skills/openspider/references/ai-search.md']) {
    assert(shipped.includes(path), `Missing ${path}`);
  }
  assert(!shipped.some((path) => path.includes('evals')));
  // The exported skill folder equals the source without evals/, file list and bytes.
  const source = join(root, 'skills/openspider');
  const expected = files(source).map((file) => relative(source, file).split(sep).join('/')).filter((path) => !path.startsWith('evals/')).sort();
  assert.deepEqual(shipped.filter((path) => path.startsWith('skills/openspider/')).map((path) => path.slice('skills/openspider/'.length)), expected);
  for (const path of expected) assert(readFileSync(join(temp, 'skills/openspider', path)).equals(readFileSync(join(source, path))), `Differs: ${path}`);
  // A stale file in a managed folder of an existing checkout is removed; other content stays.
  writeFileSync(join(temp, 'skills/openspider/references/gone.md'), 'stale');
  mkdirSync(join(temp, '.git'));
  writeFileSync(join(temp, '.git/keep'), 'x');
  assert(!exportSkillRepo(temp).some((path) => path.endsWith('gone.md')));
  readFileSync(join(temp, '.git/keep'));
  assert.throws(() => exportSkillRepo(join(root, '..out')), /outside the repository/);
  const marketplace = json(join(temp, '.claude-plugin/marketplace.json'));
  for (const skill of marketplace.plugins[0].skills) realpathSync(join(temp, skill, 'SKILL.md'));
  checkReferences(join(temp, 'skills/openspider'));
  // Every local image or link target of the README exists in the export.
  const readme = readFileSync(join(temp, 'README.md'), 'utf8');
  const targets = [...readme.matchAll(/(?:src|href)="([^"#]+)"/g), ...readme.matchAll(/\]\(([^)#]+)\)/g)].map(([, target]) => target);
  for (const target of targets.filter((target) => !/^https?:/.test(target))) realpathSync(join(temp, target));
  assert.throws(() => exportSkillRepo(join(root, 'skill-repo-out')), /outside the repository/);
});
