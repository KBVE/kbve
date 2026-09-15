#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { inspectCodexPackage, parseCodexStatus, planCodexChange } from '../lib/installer.mjs';
import { fail, parseArgs } from './cli.mjs';

const help = `Usage: node scripts/manage-codex-plugin.mjs --package <codex-package-root> (--check|--install|--uninstall)\n\nChecks or changes only the kbve-local marketplace and kbve-agent-issues plugin.\n`;
const run = (args) => execFileSync('codex', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });

try {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) process.stdout.write(help);
  else {
    if (!args.package) throw new Error('--package is required');
    const actions = ['check', 'install', 'uninstall'].filter((name) => args[name]);
    if (actions.length !== 1) throw new Error('choose exactly one of --check, --install, or --uninstall');
    run(['plugin', '--help']);
    const pkg = inspectCodexPackage(args.package);
    const status = parseCodexStatus(run(['plugin', 'marketplace', 'list', '--json']), run(['plugin', 'list', '--json']));
    const plan = planCodexChange(actions[0], pkg, status);
    process.stdout.write(`${JSON.stringify(plan, null, 2)}\n`);
    for (const command of plan.commands) run(command);
  }
} catch (error) { fail(error); }
