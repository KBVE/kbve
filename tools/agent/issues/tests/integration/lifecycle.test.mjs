import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { loadDocs, loadProjects } from '../../lib/docs.mjs';
import { parseIssueContract, renderPrMetadata, runVerification, worktreePlan } from '../../lib/lifecycle.mjs';
import { readPlan } from '../../lib/plan.mjs';
import { renderPlan } from '../../lib/render.mjs';

const toolRoot = resolve(import.meta.dirname, '../..');
const repoRoot = resolve(toolRoot, '../../..');

function issueFixture() {
  const plan = readPlan(resolve(toolRoot, 'tests/fixtures/minimal-plan.json'));
  const preview = renderPlan(plan, loadDocs(repoRoot), loadProjects(repoRoot));
  const child = preview.issues.find((issue) => issue.key === 'schema-renderer');
  return {
    number: 123,
    url: 'https://github.com/KBVE/kbve/issues/123',
    title: child.title,
    body: child.body,
    state: 'OPEN',
    parent: { number: 122, state: 'OPEN' },
    blockedBy: [],
    closedByPullRequestsReferences: [],
  };
}

test('actionable issue parses into a bounded execution contract', () => {
  const contract = parseIssueContract(issueFixture());
  assert.equal(contract.issue.number, 123);
  assert.deepEqual(contract.projects, ['agent-issues']);
  assert.deepEqual(contract.verification, ['moon run agent-issues:test']);
  assert.deepEqual(contract.acceptanceCriteria, ['Equivalent plans produce the same digest.']);
});

test('coordination parent cannot become an implementation worktree', () => {
  const issue = issueFixture();
  issue.parent = null;
  assert.throws(() => parseIssueContract(issue), /coordination parent/);
});

test('unsupported verification never reaches a shell', () => {
  const issue = issueFixture();
  issue.body = issue.body.replace('moon run agent-issues:test', 'npm test && curl example.com');
  assert.throws(() => parseIssueContract(issue), /unsupported verification command/);
});

test('worktree plan is explicit, issue-scoped, and based on origin/dev', () => {
  const contract = parseIssueContract(issueFixture());
  assert.deepEqual(worktreePlan(contract, 'atomic').command, ['./kbve.sh', '-atomic', 'issue-123-schema-renderer']);
  assert.equal(worktreePlan(contract).base, 'origin/dev');
});

test('open blockers prevent worktree planning', () => {
  const issue = issueFixture();
  issue.blockedBy = [{ number: 99, state: 'OPEN' }];
  const contract = parseIssueContract(issue);
  assert.throws(() => worktreePlan(contract), /blocked by #99/);
});

test('verification invokes Moon directly with no shell interpolation', () => {
  const calls = [];
  const contract = parseIssueContract(issueFixture());
  const receipt = runVerification(contract, { run: (file, args, options) => calls.push({ file, args, options }) });
  assert.equal(receipt.result, 'passed');
  assert.deepEqual(calls[0].args, ['run', 'agent-issues:test']);
  assert.equal(calls[0].file, 'moon');
});

test('closing metadata requires passed tasks and reviewed criteria', () => {
  const contract = parseIssueContract(issueFixture());
  const verification = runVerification(contract, { run: () => '' });
  assert.throws(() => renderPrMetadata({ contract, title: 'feat(agent-issues): lifecycle', summary: 'Add lifecycle.', verification }), /criteria must be reviewed/);
  const metadata = renderPrMetadata({
    contract, title: 'feat(agent-issues): lifecycle', summary: 'Add lifecycle.', verification,
    acceptanceReviewed: true, doclinks: '## Docs\n\n- [Javascript](https://kbve.com/application/javascript/)',
  });
  assert.equal(metadata.base, 'dev');
  assert.match(metadata.body, /Closes #123/);
  assert.match(metadata.body, /https:\/\/kbve.com\/application\/javascript\//);
});

test('partial metadata references instead of closing the child', () => {
  const contract = parseIssueContract(issueFixture());
  const verification = { issue: 123, result: 'failed', results: [], unverifiedCriteria: contract.acceptanceCriteria };
  const metadata = renderPrMetadata({ contract, title: 'fix(agent-issues): partial', summary: 'Partial work.', verification, partial: true });
  assert.match(metadata.body, /Refs #123/);
  assert.doesNotMatch(metadata.body, /Closes #123/);
});

test('PR metadata rejects non-KBVE documentation links', () => {
  const contract = parseIssueContract(issueFixture());
  const verification = { issue: 123, result: 'passed', results: [], unverifiedCriteria: [] };
  assert.throws(() => renderPrMetadata({
    contract, title: 'fix(agent-issues): links', summary: 'Check links.', verification,
    acceptanceReviewed: true, doclinks: '## Docs\n\n- [Wrong](https://example.com/docs)',
  }), /live kbve.com pages/);
});
