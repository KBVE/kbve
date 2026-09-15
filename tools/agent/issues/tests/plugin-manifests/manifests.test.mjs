import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';

const root = resolve(import.meta.dirname, '../..');
const claude = JSON.parse(readFileSync(resolve(root, '.claude-plugin/plugin.json')));
const codex = JSON.parse(readFileSync(resolve(root, '.codex-plugin/plugin.json')));

test('runtime manifests expose one identity and version', () => {
  assert.equal(claude.name, codex.name);
  assert.equal(claude.version, codex.version);
  assert.equal(claude.repository, codex.repository);
});

test('Codex exposes canonical skills without Claude hooks', () => {
  assert.equal(codex.skills, './skills/');
  assert.equal('hooks' in codex, false);
});
