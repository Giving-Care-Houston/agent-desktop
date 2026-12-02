const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const {
  chmodSync, mkdirSync, mkdtempSync, readFileSync, renameSync, writeFileSync,
} = require('node:fs');
const { tmpdir } = require('node:os');
const { join, relative } = require('node:path');
const { test } = require('node:test');
const optimize = require('../../npm/lib/windows-bin');

const BINARY = 'agent-desktop-win32-x64.exe';
const LOCAL = 'node_modules\\agent-desktop\\bin\\agent-desktop-win32-x64.exe';

function install(prefix, packageDirectory = 'agent-desktop') {
  const root = join(mkdtempSync(join(tmpdir(), 'ad-windows-bin-')), prefix);
  const bin = join(root, 'node_modules', packageDirectory, 'bin');
  mkdirSync(bin, { recursive: true });
  const launcher = join(bin, 'agent-desktop');
  writeFileSync(launcher, '#!/usr/bin/env node\nrequire("./agent-desktop");\n');
  const target = relative(root, launcher);
  writeFileSync(join(root, 'agent-desktop.cmd'), `@echo off\r\nnode "%~dp0/${target}" %*\r\n`);
  writeFileSync(join(root, 'agent-desktop.ps1'), `& node "$basedir/${target}" $args\n`);
  writeFileSync(join(root, 'agent-desktop'), [
    '#!/bin/sh',
    'basedir=$(dirname "$(echo "$0" | sed -e \'s,\\\\,/,g\')")',
    'if [ -x "$basedir/node" ]; then',
    `  exec "$basedir/node"  "$basedir/${target}" "$@"`,
    'else',
    `  exec node  "$basedir/${target}" "$@"`,
    'fi',
    '',
  ].join('\n'));
  return { root, bin, launcher };
}

function shimBytes(root) {
  return ['agent-desktop.cmd', 'agent-desktop.ps1', 'agent-desktop'].map((name) => readFileSync(join(root, name)));
}

for (const prefix of ['ascii prefix', 'Пользователь', '用户']) {
  test(`shims for a "${prefix}" install hold no absolute path, stay ASCII and survive a move`, () => {
    const { root, bin, launcher } = install(prefix);
    const launcherSource = readFileSync(launcher, 'utf8');
    writeFileSync(join(bin, BINARY), '#!/bin/sh\necho native "$@"\n');
    chmodSync(join(bin, BINARY), 0o755);
    assert.equal(optimize(bin, BINARY), true);

    assert.equal(readFileSync(join(root, 'agent-desktop.cmd'), 'utf8'),
      `@echo off\r\n"%~dp0${LOCAL}" %*\r\nexit /b %errorlevel%\r\n`);
    assert.equal(readFileSync(join(root, 'agent-desktop.ps1'), 'utf8'),
      `& (Join-Path $PSScriptRoot '${LOCAL}') @args\r\nexit $LASTEXITCODE\r\n`);
    for (const contents of shimBytes(root)) {
      assert.ok(contents.every((byte) => byte < 0x80), 'shim is ASCII');
      assert.ok(!contents.toString().includes(root), 'shim holds no absolute install path');
      assert.doesNotMatch(contents.toString(), /node(?:\.exe)?[ "\t]/);
    }
    assert.equal(readFileSync(launcher, 'utf8'), launcherSource, 'the Node launcher is untouched');

    const moved = `${root}-moved`;
    renameSync(root, moved);
    if (process.platform !== 'win32') {
      assert.equal(execFileSync('sh', [join(moved, 'agent-desktop'), 'a', 'b c'], { encoding: 'utf8' }),
        'native a b c\n');
    }
    assert.equal(optimize(join(moved, 'node_modules/agent-desktop/bin'), BINARY), false, 'a second run changes nothing');
  });
}

test('only shims that target this installation change', () => {
  const { root, bin } = install('prefix');
  writeFileSync(join(bin, BINARY), 'native');
  mkdirSync(join(root, 'node_modules/.bin'), { recursive: true });
  const unrelated = '@echo off\nnode other-package/cli.js %*\n';
  const unrelatedShell = '#!/bin/sh\nexec node other-package/cli.js "$@"\n';
  writeFileSync(join(root, 'node_modules/.bin/agent-desktop.cmd'), unrelated);
  writeFileSync(join(root, 'node_modules/.bin/agent-desktop'), unrelatedShell);
  assert.equal(optimize(bin, BINARY), true);
  assert.equal(readFileSync(join(root, 'node_modules/.bin/agent-desktop.cmd'), 'utf8'), unrelated);
  assert.equal(readFileSync(join(root, 'node_modules/.bin/agent-desktop'), 'utf8'), unrelatedShell);
});

test('a local install links the .bin shims by their own relative path', () => {
  const { root, bin } = install('project');
  writeFileSync(join(bin, BINARY), 'native');
  const dotBin = join(root, 'node_modules/.bin');
  mkdirSync(dotBin, { recursive: true });
  writeFileSync(join(dotBin, 'agent-desktop.cmd'), '@echo off\r\nnode "%~dp0\\..\\agent-desktop\\bin\\agent-desktop" %*\r\n');
  assert.equal(optimize(bin, BINARY), true);
  assert.equal(readFileSync(join(dotBin, 'agent-desktop.cmd'), 'utf8'),
    '@echo off\r\n"%~dp0..\\agent-desktop\\bin\\agent-desktop-win32-x64.exe" %*\r\nexit /b %errorlevel%\r\n');
});

test('a target that no shim can carry safely keeps the Node launcher', () => {
  const { root, bin } = install('prefix', 'agent-desktop 100%');
  writeFileSync(join(bin, BINARY), 'native');
  const before = shimBytes(root);
  assert.equal(optimize(bin, BINARY), false);
  assert.deepEqual(shimBytes(root), before);
});

test('the sh shim is rewritten only when it is an npm sh shim', () => {
  const { root, bin } = install('prefix');
  writeFileSync(join(bin, BINARY), 'native');
  const foreign = '#!/usr/bin/env node\nconsole.log("node_modules/agent-desktop/bin/agent-desktop")\n';
  writeFileSync(join(root, 'agent-desktop'), foreign);
  assert.equal(optimize(bin, BINARY), true);
  assert.equal(readFileSync(join(root, 'agent-desktop'), 'utf8'), foreign);
});
