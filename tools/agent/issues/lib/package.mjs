import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';

const PLUGIN_NAME = 'kbve-agent-issues';
const MARKETPLACE_NAME = 'kbve-local';

function copyEntries(sourceRoot, destinationRoot, entries) {
  mkdirSync(destinationRoot, { recursive: true });
  for (const entry of entries) cpSync(join(sourceRoot, entry), join(destinationRoot, entry), { recursive: true });
}

function fileInventory(root) {
  const files = [];
  const walk = (directory) => {
    for (const name of readdirSync(directory).sort()) {
      const path = join(directory, name);
      if (statSync(path).isDirectory()) walk(path);
      else files.push({ path: relative(root, path), sha256: createHash('sha256').update(readFileSync(path)).digest('hex') });
    }
  };
  walk(root);
  return files;
}

export function buildRuntimePackages(sourceRoot, outputRoot) {
  sourceRoot = resolve(sourceRoot);
  outputRoot = resolve(outputRoot);
  if (existsSync(outputRoot)) throw new Error(`output already exists: ${outputRoot}`);
  const claudeManifest = JSON.parse(readFileSync(join(sourceRoot, '.claude-plugin/plugin.json'), 'utf8'));
  const codexManifest = JSON.parse(readFileSync(join(sourceRoot, '.codex-plugin/plugin.json'), 'utf8'));
  if (claudeManifest.name !== PLUGIN_NAME || codexManifest.name !== PLUGIN_NAME) throw new Error('plugin manifests must use kbve-agent-issues');
  if (claudeManifest.version !== codexManifest.version) throw new Error('Claude and Codex plugin versions differ');

  const claudePlugin = join(outputRoot, 'claude', PLUGIN_NAME);
  copyEntries(sourceRoot, claudePlugin, ['.claude-plugin', 'commands', 'hooks', 'skills']);

  const codexRoot = join(outputRoot, 'codex');
  const codexPlugin = join(codexRoot, 'plugins', PLUGIN_NAME);
  copyEntries(sourceRoot, codexPlugin, ['.codex-plugin', 'skills']);
  const marketplacePath = join(codexRoot, '.agents', 'plugins', 'marketplace.json');
  mkdirSync(join(codexRoot, '.agents', 'plugins'), { recursive: true });
  writeFileSync(marketplacePath, `${JSON.stringify({
    name: MARKETPLACE_NAME,
    interface: { displayName: 'KBVE Local' },
    plugins: [{
      name: PLUGIN_NAME,
      source: { source: 'local', path: `./plugins/${PLUGIN_NAME}` },
      policy: { installation: 'AVAILABLE', authentication: 'ON_INSTALL' },
      category: 'Developer Tools',
    }],
  }, null, 2)}\n`);

  const receipt = {
    schemaVersion: 1, name: PLUGIN_NAME, version: codexManifest.version,
    source: sourceRoot, output: outputRoot,
    claude: { root: claudePlugin, files: fileInventory(claudePlugin) },
    codex: { root: codexRoot, plugin: codexPlugin, marketplace: MARKETPLACE_NAME, files: fileInventory(codexRoot) },
  };
  writeFileSync(join(outputRoot, 'package-receipt.json'), `${JSON.stringify(receipt, null, 2)}\n`);
  return receipt;
}

export { MARKETPLACE_NAME, PLUGIN_NAME };
