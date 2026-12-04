const assert = require('node:assert/strict');
const { execFileSync, spawnSync } = require('node:child_process');
const { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join, resolve } = require('node:path');
const { test } = require('node:test');
const { releaseVersion } = require('../../scripts/release-version');

function fixture() {
  const root = mkdtempSync(join(tmpdir(), 'ad-release-gate-'));
  for (const name of ['scripts', 'npm', 'tools']) mkdirSync(join(root, name));
  writeFileSync(join(root, 'npm/package.json'), '{"version":"0.9.0"}');
  writeFileSync(join(root, 'Cargo.toml'), '[workspace.package]\nversion = "0.10.2"\n');
  writeFileSync(join(root, 'scripts/check-release-consistency.sh'), 'exit 0\n');
  mkdirSync(join(root, '.github/workflows'), { recursive: true });
  for (const workflow of ['ci.yml', 'supply-chain.yml']) {
    writeFileSync(join(root, '.github/workflows', workflow), '');
  }
  writeFileSync(join(root, 'tools/npm'), '#!/bin/sh\nprintf "%s\\n" "$TEST_NPM_VERSION"\n', { mode: 0o755 });
  writeFileSync(join(root, 'tools/gh'), `#!/bin/sh
if [ "$1" = release ]; then exit "$TEST_GITHUB_STATUS"; fi
printf "%s\\n" "$*" >> "$TEST_GH_LOG"
case "$*" in
  *actions/workflows/*)
    if [ "\${TEST_FAIL_ONCE:-}" = 1 ] && [ ! -f "\$TEST_GH_LOG.failed" ]; then
      touch "\$TEST_GH_LOG.failed"
      exit 1
    fi
    case "$*" in
      *"/\${TEST_CHECK_WORKFLOW:-ci.yml}/"*) ;;
      *) printf "%s\\n" "completed success"; exit 0 ;;
    esac
    if [ "\${TEST_CHECK_STATE:-}" = api-error ]; then exit 1; fi
    if [ -n "\${TEST_INITIAL_STATE:-}" ] && [ ! -f "$TEST_GH_LOG.polled" ]; then
      printf "%s\\n" "$TEST_INITIAL_STATE"
    else
      printf "%s\\n" "\${TEST_CHECK_STATE:-completed success}"
    fi
    ;;
esac
`, { mode: 0o755 });
  writeFileSync(join(root, 'tools/sleep'), '#!/bin/sh\ntouch "$TEST_GH_LOG.polled"\n', { mode: 0o755 });
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
  git('init', '-q');
  git('config', 'user.name', 'Release Fixture');
  git('config', 'user.email', 'fixture@example.invalid');
  git('add', '.');
  git('commit', '-qm', 'test: create release fixture');
  return { root, git };
}

for (const scenario of [
  { name: 'unchanged published version skips publication', npm: '0.10.2', github: '0', release: 'false', githubRelease: 'false' },
  { name: 'new version prepares publication', npm: '0.10.1', github: '1', release: 'true', githubRelease: 'true' },
  { name: 'missing checks wait before preparing publication', npm: '0.10.1', github: '1', release: 'true', githubRelease: 'true', initial: 'missing' },
  { name: 'running checks wait before preparing publication', npm: '0.10.1', github: '1', release: 'true', githubRelease: 'true', initial: 'in_progress' },
  { name: 'missing GitHub release rebuilds the tagged source without republishing npm', npm: '0.10.2', github: '1', release: 'false', githubRelease: 'true', tagged: true },
]) {
  test(scenario.name, { skip: process.platform === 'win32' }, () => {
    const { root, git } = fixture();
    const source = git('rev-parse', 'HEAD');
    if (scenario.tagged) {
      git('tag', '--no-sign', '-m', 'test: release fixture', 'v0.10.2');
      writeFileSync(join(root, 'later.txt'), 'subsequent main commit');
      git('add', '.');
      git('commit', '-qm', 'test: advance main after tag');
    }
    const output = join(root, 'output');
    const log = join(root, 'gh.log');
    writeFileSync(log, '');
    execFileSync('bash', [resolve(__dirname, '../../scripts/prepare-release.sh')], {
      cwd: root,
      env: { ...process.env, PATH: `${join(root, 'tools')}:${process.env.PATH}`,
        GH_REPO: 'fixture/agent-desktop', GITHUB_OUTPUT: output,
        TEST_NPM_VERSION: scenario.npm, TEST_GITHUB_STATUS: scenario.github, TEST_GH_LOG: log,
        TEST_INITIAL_STATE: scenario.initial ?? '' },
    });
    const values = Object.fromEntries(readFileSync(output, 'utf8').trim().split('\n').map((line) => line.split('=')));
    assert.equal(values.should_release, scenario.release);
    assert.equal(values.needs_github_release, scenario.githubRelease);
    assert.equal(values.source_sha, source);
    assert.equal(values.tag_name, 'v0.10.2');
    const calls = readFileSync(log, 'utf8').trim().split('\n').filter(Boolean);
    const checks = calls.filter((call) => call.includes('/actions/workflows/'));
    const tagCalls = calls.filter((call) => call.includes('/git/refs'));
    if (scenario.githubRelease === 'true') {
      assert.equal(checks.length, scenario.initial ? 4 : 2);
      for (const workflow of ['ci.yml', 'supply-chain.yml']) {
        assert.ok(checks.some((call) => call.includes(`/workflows/${workflow}/runs`)));
      }
      for (const call of checks) {
        assert.ok(call.includes(`-f head_sha=${source} -f branch=main -f event=push -f per_page=1`));
      }
    } else {
      assert.deepEqual(calls, []);
    }
    if (scenario.release === 'true') {
      assert.equal(tagCalls.length, 1);
      assert.ok(calls.at(-1).includes(`sha=${source}`));
    } else {
      assert.deepEqual(tagCalls, []);
    }
  });
}

test('waits only on workflows that exist in the repository', () => {
  const script = readFileSync(resolve(__dirname, '../../scripts/wait-release-checks.sh'), 'utf8');
  const list = script.match(/WORKFLOWS=\(([^)]+)\)/)?.[1].trim().split(/\s+/);
  assert.ok(list?.length, 'wait-release-checks.sh must name its workflows');
  for (const workflow of list) {
    assert.ok(
      existsSync(resolve(__dirname, '../../.github/workflows', workflow)),
      `${workflow} must exist in .github/workflows`,
    );
  }
});

test('a removed workflow fails preparation instead of waiting', { skip: process.platform === 'win32' }, () => {
  const { root } = fixture();
  rmSync(join(root, '.github/workflows/supply-chain.yml'));
  const output = join(root, 'output');
  const log = join(root, 'gh.log');
  writeFileSync(output, '');
  writeFileSync(log, '');
  const result = spawnSync('bash', [resolve(__dirname, '../../scripts/prepare-release.sh')], {
    cwd: root, encoding: 'utf8',
    env: { ...process.env, PATH: `${join(root, 'tools')}:${process.env.PATH}`,
      GH_REPO: 'fixture/agent-desktop', GITHUB_OUTPUT: output,
      TEST_NPM_VERSION: '0.10.1', TEST_GITHUB_STATUS: '1', TEST_GH_LOG: log,
      TEST_INITIAL_STATE: 'missing' },
  });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /supply-chain\.yml is not in \.github\/workflows/);
  assert.equal(readFileSync(output, 'utf8'), '');
  assert.doesNotMatch(readFileSync(log, 'utf8'), /\/git\/refs/);
});

test('retries a transient check API error before creating the tag', { skip: process.platform === 'win32' }, () => {
  const { root, git } = fixture();
  const source = git('rev-parse', 'HEAD');
  const output = join(root, 'output');
  const log = join(root, 'gh.log');
  writeFileSync(output, '');
  writeFileSync(log, '');
  const result = spawnSync('bash', [resolve(__dirname, '../../scripts/prepare-release.sh')], {
    cwd: root, encoding: 'utf8',
    env: { ...process.env, PATH: `${join(root, 'tools')}:${process.env.PATH}`,
      GH_REPO: 'fixture/agent-desktop', GITHUB_OUTPUT: output,
      TEST_NPM_VERSION: '0.10.1', TEST_GITHUB_STATUS: '1', TEST_GH_LOG: log,
      TEST_FAIL_ONCE: '1' },
  });
  assert.equal(result.status, 0, result.stderr);
  const values = Object.fromEntries(readFileSync(output, 'utf8').trim().split('\n').map((line) => line.split('=')));
  assert.equal(values.should_release, 'true');
  assert.equal(values.source_sha, source);
  const calls = readFileSync(log, 'utf8').trim().split('\n').filter(Boolean);
  assert.equal(calls.filter((call) => call.includes('/actions/workflows/')).length, 3);
  assert.equal(calls.filter((call) => call.includes('/git/refs')).length, 1);
});

test('a cancelled run names the commit to rerun', { skip: process.platform === 'win32' }, () => {
  const { root } = fixture();
  const output = join(root, 'output');
  const log = join(root, 'gh.log');
  writeFileSync(output, '');
  writeFileSync(log, '');
  const result = spawnSync('bash', [resolve(__dirname, '../../scripts/prepare-release.sh')], {
    cwd: root, encoding: 'utf8',
    env: { ...process.env, PATH: `${join(root, 'tools')}:${process.env.PATH}`,
      GH_REPO: 'fixture/agent-desktop', GITHUB_OUTPUT: output,
      TEST_NPM_VERSION: '0.10.1', TEST_GITHUB_STATUS: '1', TEST_GH_LOG: log,
      TEST_CHECK_WORKFLOW: 'ci.yml', TEST_CHECK_STATE: 'completed cancelled' },
  });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /was cancelled/);
  assert.match(result.stderr, /Rerun it for that commit/);
  assert.equal(readFileSync(output, 'utf8'), '');
});

test('main runs are not cancelled by later pushes', () => {
  for (const workflow of ['ci.yml', 'supply-chain.yml']) {
    const text = readFileSync(resolve(__dirname, '../../.github/workflows', workflow), 'utf8');
    assert.ok(
      text.includes("cancel-in-progress: ${{ github.event_name == 'pull_request' }}"),
      `${workflow} must not cancel main runs`,
    );
  }
});

test('unsuccessful checks and API errors prevent tag creation and release outputs', { skip: process.platform === 'win32' }, () => {
  for (const [workflow, state] of [
    ['ci.yml', 'completed failure'],
    ['supply-chain.yml', 'completed skipped'],
    ['ci.yml', 'completed neutral'],
    ['supply-chain.yml', 'api-error'],
  ]) {
    const { root } = fixture();
    const output = join(root, 'output');
    const log = join(root, 'gh.log');
    writeFileSync(output, '');
    const result = spawnSync('bash', [resolve(__dirname, '../../scripts/prepare-release.sh')], {
      cwd: root, encoding: 'utf8',
      env: { ...process.env, PATH: `${join(root, 'tools')}:${process.env.PATH}`,
        GH_REPO: 'fixture/agent-desktop', GITHUB_OUTPUT: output,
        TEST_NPM_VERSION: '0.10.1', TEST_GITHUB_STATUS: '1', TEST_GH_LOG: log,
        TEST_CHECK_WORKFLOW: workflow, TEST_CHECK_STATE: state },
    });
    assert.notEqual(result.status, 0, state);
    assert.equal(readFileSync(output, 'utf8'), '', state);
    assert.doesNotMatch(readFileSync(log, 'utf8'), /\/git\/refs/, state);
  }
});

test('release checkout accepts only commits in the triggering history', { skip: process.platform === 'win32' }, () => {
  const { root, git } = fixture();
  const ancestor = git('rev-parse', 'HEAD');
  writeFileSync(join(root, 'later.txt'), 'trusted main change');
  git('add', '.');
  git('commit', '-qm', 'test: advance trusted main');
  const workflow = git('rev-parse', 'HEAD');
  git('checkout', '--orphan', 'unrelated');
  git('commit', '-qm', 'test: create unrelated history');
  const unrelated = git('rev-parse', 'HEAD');
  git('checkout', '--detach', workflow);
  for (const scenario of [
    { source: unrelated }, { source: 'main; exit 0' }, { source: ancestor },
    { source: ancestor, differentOwner: '1' },
  ]) {
    git('checkout', '--detach', workflow);
    const { source, differentOwner } = scenario;
    const result = spawnSync('bash', [resolve(__dirname, '../../scripts/checkout-release-source.sh')], {
      cwd: root, encoding: 'utf8',
      env: { ...process.env, RELEASE_SOURCE_SHA: source, RELEASE_WORKFLOW_SHA: workflow,
        GIT_TEST_ASSUME_DIFFERENT_OWNER: differentOwner },
    });
    assert.equal(result.status, source === ancestor ? 0 : 1, result.stderr);
    assert.equal(git('rev-parse', 'HEAD'), source === ancestor ? ancestor : workflow);
  }
});

test('version comes only from the workspace package section', () => {
  const toml = '[package]\nversion = "9.9.9"\n[workspace.package]\nversion = "1.2.3"\n[dependencies]\nversion = "8.8.8"\n';
  assert.equal(releaseVersion(toml), '1.2.3');
  assert.equal(releaseVersion(toml.replaceAll('\n', '\r\n')), '1.2.3');
  for (const version of ['', '1.2', 'v1.2.3', '1.2.3;echo bad', '01.2.3']) {
    assert.throws(() => releaseVersion(`[workspace.package]\nversion = "${version}"\n`));
  }
  assert.throws(() => releaseVersion('[package]\nversion = "1.2.3"\n'));
});
