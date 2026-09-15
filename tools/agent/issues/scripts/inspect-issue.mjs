#!/usr/bin/env node
import { GhIssueStore } from '../lib/github.mjs';
import { parseIssueContract, worktreePlan } from '../lib/lifecycle.mjs';
import { fail, parseArgs } from './cli.mjs';

const help = `Usage: node scripts/inspect-issue.mjs --issue <number> [--kind atomic|trunk]\n\nReads one actionable KBVE child issue and emits its execution and worktree contract.\n`;

try {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) process.stdout.write(help);
  else {
    const number = Number(args.issue);
    if (!Number.isInteger(number) || number < 1) throw new Error('--issue must be a positive integer');
    const store = new GhIssueStore({ project: null });
    const contract = parseIssueContract(await store.getIssue(number));
    process.stdout.write(`${JSON.stringify({ contract, worktree: worktreePlan(contract, args.kind ?? 'trunk') }, null, 2)}\n`);
  }
} catch (error) { fail(error); }
