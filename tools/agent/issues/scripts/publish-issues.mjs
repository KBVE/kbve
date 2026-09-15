#!/usr/bin/env node
import { GhIssueStore } from '../lib/github.mjs';
import { loadDocs, loadProjects } from '../lib/docs.mjs';
import { readPlan, validatePlan } from '../lib/plan.mjs';
import { publishPlan } from '../lib/publish.mjs';
import { renderPlan } from '../lib/render.mjs';
import { fail, findRepoRoot, parseArgs, resolveInput } from './cli.mjs';

const help = `Usage: node scripts/publish-issues.mjs --file <plan.json> --approved <sha256:digest> [--allow-update]\n\nPublishes only the validated plan bound to the supplied approval digest.\n`;

try {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) process.stdout.write(help);
  else {
    if (!args.file) throw new Error('--file is required');
    if (!args.approved) throw new Error('--approved is required');
    const root = findRepoRoot();
    const plan = readPlan(resolveInput(args.file, root));
    const projects = loadProjects(root);
    const errors = validatePlan(plan, { projects });
    if (errors.length) throw new Error(`plan validation failed:\n${errors.map((error) => `- ${error}`).join('\n')}`);
    const preview = renderPlan(plan, loadDocs(root), projects);
    const store = new GhIssueStore({ repository: plan.repository, project: plan.project });
    const receipt = await publishPlan({ plan, preview, approvedDigest: args.approved, store, allowUpdate: args['allow-update'] });
    process.stdout.write(`${JSON.stringify(receipt, null, 2)}\n`);
  }
} catch (error) {
  if (error.receipt) process.stdout.write(`${JSON.stringify(error.receipt, null, 2)}\n`);
  fail(error);
}
