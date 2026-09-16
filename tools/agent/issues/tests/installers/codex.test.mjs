import assert from 'node:assert/strict';
import test from 'node:test';
import { parseCodexStatus, planCodexChange } from '../../lib/installer.mjs';

const pkg = { root: '/tmp/kbve-package', marketplace: 'kbve-local', plugin: 'kbve-agent-issues', version: '0.1.0' };

test('fresh install registers marketplace before plugin', () => {
  const plan = planCodexChange('install', pkg, { marketplace: null, plugin: null });
  assert.deepEqual(plan.commands, [
    ['plugin', 'marketplace', 'add', '/tmp/kbve-package', '--json'],
    ['plugin', 'add', 'kbve-agent-issues@kbve-local', '--json'],
  ]);
});

test('update removes only owned plugin cache before reinstall', () => {
  const status = { marketplace: { name: 'kbve-local', root: '/tmp/kbve-package' }, plugin: { name: 'kbve-agent-issues' } };
  const plan = planCodexChange('install', pkg, status);
  assert.deepEqual(plan.commands, [
    ['plugin', 'remove', 'kbve-agent-issues@kbve-local', '--json'],
    ['plugin', 'add', 'kbve-agent-issues@kbve-local', '--json'],
  ]);
});

test('uninstall removes only owned plugin and marketplace', () => {
  const status = { marketplace: { name: 'kbve-local', root: '/tmp/kbve-package' }, plugin: { name: 'kbve-agent-issues' } };
  const plan = planCodexChange('uninstall', pkg, status);
  assert.deepEqual(plan.commands, [
    ['plugin', 'remove', 'kbve-agent-issues@kbve-local', '--json'],
    ['plugin', 'marketplace', 'remove', 'kbve-local', '--json'],
  ]);
});

test('installer refuses a marketplace name owned by another path', () => {
  assert.throws(() => planCodexChange('install', pkg, {
    marketplace: { name: 'kbve-local', root: '/tmp/someone-else' }, plugin: null,
  }), /owned by another path/);
});

test('structured Codex status selects only the KBVE marketplace plugin', () => {
  const status = parseCodexStatus(
    JSON.stringify({ marketplaces: [{ name: 'kbve-local', root: '/tmp/kbve-package' }] }),
    JSON.stringify({ installed: [{ name: 'other', marketplaceName: 'kbve-local' }, { name: 'kbve-agent-issues', marketplaceName: 'kbve-local' }] }),
  );
  assert.equal(status.plugin.name, 'kbve-agent-issues');
});
