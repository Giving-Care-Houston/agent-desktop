const { execFileSync } = require('node:child_process');
const { readFileSync } = require('node:fs');
const { resolve } = require('node:path');
const { DOCS_PATH, changelogReleases, renderDocsChangelog } = require('./docs-changelog');
const { releaseVersion } = require('./release-version');

function baseRef(argv) {
  const index = argv.indexOf('--base');
  if (index === -1) return process.env.BASE_REF ?? 'HEAD';
  const value = argv[index + 1];
  if (!value) throw new Error('--base needs a git revision');
  return value;
}

function versionAt(root, ref) {
  const toml = execFileSync('git', ['show', `${ref}:Cargo.toml`], {
    cwd: root,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'ignore'],
  });
  return releaseVersion(toml);
}

function firstDifference(expected, actual) {
  const left = expected.split('\n');
  const right = actual.split('\n');
  for (let index = 0; index < Math.max(left.length, right.length); index += 1) {
    if (left[index] !== right[index]) {
      return { line: index + 1, expected: left[index] ?? '', actual: right[index] ?? '' };
    }
  }
  return null;
}

function check(root = process.cwd(), base = 'HEAD') {
  const headVersion = releaseVersion(readFileSync(resolve(root, 'Cargo.toml'), 'utf8'));
  let baseVersion;
  try {
    baseVersion = versionAt(root, base);
  } catch {
    throw new Error(`cannot read the workspace version from Cargo.toml at ${base}`);
  }
  if (baseVersion === headVersion) {
    console.log(`docs changelog: workspace version is unchanged at ${headVersion}, skipping`);
    return;
  }

  const changelog = readFileSync(resolve(root, 'CHANGELOG.md'), 'utf8');
  const newest = changelogReleases(changelog)[0];
  if (newest?.version !== headVersion) {
    throw new Error(
      `CHANGELOG.md starts at ${newest?.version ?? 'no release'}, but Cargo.toml is ${headVersion}. ` +
        `Add the ${headVersion} section to CHANGELOG.md.`,
    );
  }

  const expected = renderDocsChangelog(changelog);
  const actual = readFileSync(resolve(root, DOCS_PATH), 'utf8').replaceAll('\r\n', '\n');
  const difference = firstDifference(expected, actual);
  if (difference) {
    throw new Error(
      `${DOCS_PATH} does not match CHANGELOG.md for ${headVersion}.\n` +
        `  first difference at line ${difference.line}\n` +
        `    expected: ${difference.expected}\n` +
        `    found:    ${difference.actual}\n` +
        '  Run `node scripts/sync-docs-changelog.js` and commit the result.',
    );
  }
  console.log(`docs changelog: ${DOCS_PATH} matches CHANGELOG.md for ${headVersion}`);
}

if (require.main === module) {
  try {
    check(process.cwd(), baseRef(process.argv.slice(2)));
  } catch (error) {
    console.error(`FAIL: ${error.message}`);
    process.exitCode = 1;
  }
}

module.exports = { check };
