#!/usr/bin/env node
import { loadProjects } from '../lib/docs.mjs';
import { readPlan, validatePlan } from '../lib/plan.mjs';
import { fail, findRepoRoot, parseArgs, resolveInput } from './cli.mjs';

const help = `Usage: node scripts/validate-issues.mjs --file <plan.json> [--format text|json]\n\nPerforms deterministic local validation. It never writes to GitHub.\n`;

try {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) process.stdout.write(help);
  else {
    if (!args.file) throw new Error('--file is required');
    const root = findRepoRoot();
    const plan = readPlan(resolveInput(args.file, root));
    const errors = validatePlan(plan, { projects: loadProjects(root) });
    const result = { valid: errors.length === 0, errors };
    if ((args.format ?? 'text') === 'json') process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
    else process.stdout.write(errors.length ? `Invalid plan:\n${errors.map((error) => `- ${error}`).join('\n')}\n` : `Valid issue plan: ${plan.planId}\n`);
    if (errors.length) process.exitCode = 1;
  }
} catch (error) { fail(error); }
