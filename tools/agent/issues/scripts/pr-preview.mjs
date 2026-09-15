#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { GhIssueStore } from '../lib/github.mjs';
import { parseIssueContract, renderPrMetadata } from '../lib/lifecycle.mjs';
import { fail, findRepoRoot, parseArgs, resolveInput } from './cli.mjs';

const help = `Usage: node scripts/pr-preview.mjs --issue <number> --title <conventional-title> --summary <summary> --verification <receipt.json> --doclinks <file> [--acceptance-reviewed] [--partial]\n\nRenders PR metadata only. It does not push or create a pull request.\n`;

try {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) process.stdout.write(help);
  else {
    const number = Number(args.issue);
    if (!Number.isInteger(number) || number < 1) throw new Error('--issue must be a positive integer');
    if (!args.verification) throw new Error('--verification is required');
    if (!args.doclinks) throw new Error('--doclinks is required; provide the captured output of moon run commit:doclinks');
    const root = findRepoRoot();
    execFileSync('node', ['tools/commit/validate.mjs', '--title', args.title ?? ''], { cwd: root, stdio: ['ignore', 'pipe', 'pipe'] });
    const contract = parseIssueContract(await new GhIssueStore({ project: null }).getIssue(number));
    const verification = JSON.parse(readFileSync(resolveInput(args.verification, root), 'utf8'));
    const doclinks = readFileSync(resolveInput(args.doclinks, root), 'utf8');
    const metadata = renderPrMetadata({
      contract, title: args.title, summary: args.summary, verification, doclinks,
      partial: args.partial, acceptanceReviewed: args['acceptance-reviewed'],
    });
    process.stdout.write(`${JSON.stringify(metadata, null, 2)}\n`);
  }
} catch (error) { fail(error); }
