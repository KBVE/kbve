import { readFileSync, realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { MARKETPLACE_NAME, PLUGIN_NAME } from './package.mjs';

export function inspectCodexPackage(root) {
  root = realpathSync(resolve(root));
  const marketplace = JSON.parse(readFileSync(join(root, '.agents/plugins/marketplace.json'), 'utf8'));
  const plugin = JSON.parse(readFileSync(join(root, `plugins/${PLUGIN_NAME}/.codex-plugin/plugin.json`), 'utf8'));
  if (marketplace.name !== MARKETPLACE_NAME) throw new Error(`expected marketplace ${MARKETPLACE_NAME}`);
  if (plugin.name !== PLUGIN_NAME) throw new Error(`expected plugin ${PLUGIN_NAME}`);
  const entry = marketplace.plugins?.find((item) => item.name === PLUGIN_NAME);
  if (!entry || entry.source?.path !== `./plugins/${PLUGIN_NAME}`) throw new Error('marketplace plugin source is invalid');
  return { root, marketplace: MARKETPLACE_NAME, plugin: PLUGIN_NAME, version: plugin.version };
}

export function parseCodexStatus(marketplacesJson, pluginsJson) {
  const marketplaces = JSON.parse(marketplacesJson).marketplaces ?? [];
  const installed = JSON.parse(pluginsJson).installed ?? [];
  return {
    marketplace: marketplaces.find((item) => item.name === MARKETPLACE_NAME) ?? null,
    plugin: installed.find((item) => item.name === PLUGIN_NAME && item.marketplaceName === MARKETPLACE_NAME) ?? null,
  };
}

export function planCodexChange(action, pkg, status) {
  if (!['check', 'install', 'uninstall'].includes(action)) throw new Error(`unsupported installer action: ${action}`);
  if (status.marketplace && resolve(status.marketplace.root) !== pkg.root) {
    throw new Error(`marketplace ${MARKETPLACE_NAME} is owned by another path: ${status.marketplace.root}`);
  }
  const commands = [];
  if (action === 'install') {
    if (!status.marketplace) commands.push(['plugin', 'marketplace', 'add', pkg.root, '--json']);
    if (status.plugin) commands.push(['plugin', 'remove', `${PLUGIN_NAME}@${MARKETPLACE_NAME}`, '--json']);
    commands.push(['plugin', 'add', `${PLUGIN_NAME}@${MARKETPLACE_NAME}`, '--json']);
  } else if (action === 'uninstall') {
    if (status.plugin) commands.push(['plugin', 'remove', `${PLUGIN_NAME}@${MARKETPLACE_NAME}`, '--json']);
    if (status.marketplace) commands.push(['plugin', 'marketplace', 'remove', MARKETPLACE_NAME, '--json']);
  }
  return { action, package: pkg, status, commands };
}
