#!/usr/bin/env node
import { accessSync, readFileSync, statSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const required = [
  '.claude-plugin/plugin.json', '.codex-plugin/plugin.json', 'hooks/hooks.json',
  'hooks/run-hook.cmd', 'hooks/session-start', 'schemas/issue-plan.schema.json', 'scripts/publish-issues.mjs',
  'scripts/inspect-issue.mjs', 'scripts/verify-issue.mjs', 'scripts/pr-preview.mjs',
  'scripts/package-plugins.mjs', 'scripts/manage-codex-plugin.mjs',
  'skills/using-agent-issues/SKILL.md',
];
for (const file of required) accessSync(resolve(root, file));
const claude = JSON.parse(readFileSync(resolve(root, '.claude-plugin/plugin.json')));
const codex = JSON.parse(readFileSync(resolve(root, '.codex-plugin/plugin.json')));
if (claude.name !== codex.name || claude.version !== codex.version) throw new Error('plugin names and versions must match');
if (codex.hooks) throw new Error('Codex manifest must not declare Claude hooks');
if (codex.skills !== './skills/') throw new Error('Codex manifest must expose ./skills/');
for (const file of ['hooks/run-hook.cmd', 'hooks/session-start']) {
  if (!(statSync(resolve(root, file)).mode & 0o111)) throw new Error(`${file} must be executable`);
}
process.stdout.write(`Valid plugin package: ${codex.name}@${codex.version}\n`);
