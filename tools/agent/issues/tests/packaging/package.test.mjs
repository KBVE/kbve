import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { buildRuntimePackages } from '../../lib/package.mjs';

const source = resolve(import.meta.dirname, '../..');

test('runtime packages share version and canonical skill set', () => {
  const temporary = mkdtempSync(join(tmpdir(), 'kbve-agent-package-'));
  const output = join(temporary, 'dist');
  try {
    const receipt = buildRuntimePackages(source, output);
    assert.equal(receipt.name, 'kbve-agent-issues');
    const claude = JSON.parse(readFileSync(join(output, 'claude/kbve-agent-issues/.claude-plugin/plugin.json')));
    const codex = JSON.parse(readFileSync(join(output, 'codex/plugins/kbve-agent-issues/.codex-plugin/plugin.json')));
    assert.equal(claude.version, codex.version);
    const canonicalSkills = readdirSync(join(source, 'skills')).sort();
    assert.deepEqual(readdirSync(join(output, 'claude/kbve-agent-issues/skills')).sort(), canonicalSkills);
    assert.deepEqual(readdirSync(join(output, 'codex/plugins/kbve-agent-issues/skills')).sort(), canonicalSkills);
  } finally { rmSync(temporary, { recursive: true, force: true }); }
});

test('packages exclude repository-only executable and test trees', () => {
  const temporary = mkdtempSync(join(tmpdir(), 'kbve-agent-package-'));
  const output = join(temporary, 'dist');
  try {
    buildRuntimePackages(source, output);
    const claude = join(output, 'claude/kbve-agent-issues');
    const codex = join(output, 'codex/plugins/kbve-agent-issues');
    for (const root of [claude, codex]) {
      assert.equal(existsSync(join(root, 'lib')), false);
      assert.equal(existsSync(join(root, 'scripts')), false);
      assert.equal(existsSync(join(root, 'tests')), false);
    }
    assert.equal(existsSync(join(claude, 'hooks/session-start')), true);
    assert.equal(existsSync(join(codex, 'hooks')), false);
  } finally { rmSync(temporary, { recursive: true, force: true }); }
});

test('packager refuses to overwrite an existing destination', () => {
  const temporary = mkdtempSync(join(tmpdir(), 'kbve-agent-package-'));
  try {
    assert.throws(() => buildRuntimePackages(source, temporary), /output already exists/);
  } finally { rmSync(temporary, { recursive: true, force: true }); }
});
