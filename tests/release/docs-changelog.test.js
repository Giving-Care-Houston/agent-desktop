const assert = require('node:assert/strict');
const { execFileSync, spawnSync } = require('node:child_process');
const { mkdirSync, mkdtempSync, readFileSync, writeFileSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join, resolve } = require('node:path');
const { test } = require('node:test');
const { DOCS_PATH, renderDocsChangelog } = require('../../scripts/docs-changelog');

const SCRIPTS = resolve(__dirname, '../../scripts');

function run(script, cwd, argv = []) {
  return spawnSync('node', [join(SCRIPTS, script), ...argv], { cwd, encoding: 'utf8' });
}

function fixture() {
  const root = mkdtempSync(join(tmpdir(), 'ad-docs-changelog-'));
  mkdirSync(join(root, 'apps/docs/content/docs'), { recursive: true });
  writeFileSync(join(root, 'Cargo.toml'), '[workspace.package]\nversion = "1.0.0"\n');
  writeFileSync(join(root, 'CHANGELOG.md'), changelog('1.0.0'));
  writeFileSync(join(root, DOCS_PATH), renderDocsChangelog(changelog('1.0.0')));
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
  git('init', '-q');
  git('config', 'user.name', 'Docs Fixture');
  git('config', 'user.email', 'fixture@example.invalid');
  git('add', '.');
  git('commit', '-qm', 'test: create docs changelog fixture');
  return root;
}

function changelog(newest) {
  return `# Changelog

## [${newest}](https://example.test/compare/v0.9.0...v${newest}) (2026-01-01)

### Features

* add <thing> with {braces} and \`code <x>\` and one — two

## [0.9.0](https://example.test/compare/v0.8.0...v0.9.0) (2025-12-01)

### Bug Fixes

* fix it
`;
}

test('renders MDX-safe prose and leaves code alone', () => {
  const rendered = renderDocsChangelog(changelog('1.0.0'));
  assert.ok(rendered.startsWith('---\ntitle: Changelog\n'));
  assert.ok(!rendered.includes('# Changelog\n'));
  assert.ok(rendered.includes('add &lt;thing> with \\{braces\\} and'));
  assert.ok(rendered.includes('`code <x>`'));
  assert.ok(rendered.includes('one: two'));
  assert.ok(!rendered.includes('—'));
  assert.equal(rendered, renderDocsChangelog(changelog('1.0.0').replaceAll('\n', '\r\n')));
});

test('keeps fenced code blocks verbatim', () => {
  const rendered = renderDocsChangelog(changelog('1.0.0') + '\n```\nconst x = {a: 1};\n```\n');
  assert.ok(rendered.includes('```\nconst x = {a: 1};\n```'));
});

test('passes when the version did not change', { skip: process.platform === 'win32' }, () => {
  const root = fixture();
  const result = run('check-docs-changelog.js', root);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /version is unchanged at 1\.0\.0, skipping/);
});

test('fails a release bump until CHANGELOG.md and the docs page cover it', { skip: process.platform === 'win32' }, () => {
  const root = fixture();
  writeFileSync(join(root, 'Cargo.toml'), '[workspace.package]\nversion = "1.1.0"\n');

  const missingEntry = run('check-docs-changelog.js', root);
  assert.equal(missingEntry.status, 1);
  assert.match(missingEntry.stderr, /Add the 1\.1\.0 section to CHANGELOG\.md/);

  writeFileSync(join(root, 'CHANGELOG.md'), changelog('1.1.0').replace('(2026-01-01)', '(2026-02-01)'));
  const staleDocs = run('check-docs-changelog.js', root);
  assert.equal(staleDocs.status, 1);
  assert.match(staleDocs.stderr, /does not match CHANGELOG\.md for 1\.1\.0/);
  assert.match(staleDocs.stderr, /node scripts\/sync-docs-changelog\.js/);

  const sync = run('sync-docs-changelog.js', root);
  assert.equal(sync.status, 0, sync.stderr);
  const synced = run('check-docs-changelog.js', root);
  assert.equal(synced.status, 0, synced.stderr);
  assert.match(synced.stdout, /matches CHANGELOG\.md for 1\.1\.0/);
  assert.equal(readFileSync(join(root, DOCS_PATH), 'utf8'), renderDocsChangelog(readFileSync(join(root, 'CHANGELOG.md'), 'utf8')));
});
