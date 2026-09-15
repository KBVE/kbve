#!/usr/bin/env node
import { loadDocs, loadProjects } from '../lib/docs.mjs';
import { readPlan, validatePlan } from '../lib/plan.mjs';
import { renderPlan, renderPreviewMarkdown } from '../lib/render.mjs';
import { fail, findRepoRoot, parseArgs, resolveInput } from './cli.mjs';

const help = `Usage: node scripts/render-issues.mjs --file <plan.json> [--format markdown|json]\n\nValidates and renders a read-only approval preview. It never writes to GitHub.\n`;

try {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) process.stdout.write(help);
  else {
    if (!args.file) throw new Error('--file is required');
    const root = findRepoRoot();
    const plan = readPlan(resolveInput(args.file, root));
    const projects = loadProjects(root);
    const errors = validatePlan(plan, { projects });
    if (errors.length) throw new Error(`plan validation failed:\n${errors.map((error) => `- ${error}`).join('\n')}`);
    const preview = renderPlan(plan, loadDocs(root), projects);
    process.stdout.write(args.format === 'json' ? `${JSON.stringify(preview, null, 2)}\n` : renderPreviewMarkdown(preview));
  }
} catch (error) { fail(error); }
