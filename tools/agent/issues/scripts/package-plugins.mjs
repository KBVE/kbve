#!/usr/bin/env node
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildRuntimePackages } from '../lib/package.mjs';
import { fail, parseArgs } from './cli.mjs';

const help = `Usage: node scripts/package-plugins.mjs --output <new-directory>\n\nStages Claude and Codex packages from the canonical plugin root.\n`;

try {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) process.stdout.write(help);
  else {
    if (!args.output) throw new Error('--output is required');
    const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
    process.stdout.write(`${JSON.stringify(buildRuntimePackages(root, args.output), null, 2)}\n`);
  }
} catch (error) { fail(error); }
