#!/usr/bin/env node
import { GhIssueStore } from '../lib/github.mjs';
import { parseIssueContract, runVerification } from '../lib/lifecycle.mjs';
import { writeFileSync } from 'node:fs';
import { fail, parseArgs } from './cli.mjs';

const help = `Usage: node scripts/verify-issue.mjs --issue <number> [--output <receipt.json>]\n\nRuns only the fully-qualified Moon targets declared by an actionable KBVE child issue.\n`;

try {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) process.stdout.write(help);
  else {
    const number = Number(args.issue);
    if (!Number.isInteger(number) || number < 1) throw new Error('--issue must be a positive integer');
    const contract = parseIssueContract(await new GhIssueStore({ project: null }).getIssue(number));
    const receipt = runVerification(contract);
    const json = `${JSON.stringify(receipt, null, 2)}\n`;
    if (args.output) writeFileSync(args.output, json, { flag: 'wx' });
    else process.stdout.write(json);
    if (receipt.result !== 'passed') process.exitCode = 1;
  }
} catch (error) { fail(error); }
