import assert from 'node:assert/strict';
import { test } from 'node:test';

import { releaseRun, shouldRefresh } from './release-queue.mjs';

const sha = 'a'.repeat(40);
const repo = 'KBVE/kbve';
const run = {
    event: 'pull_request_review', conclusion: 'success', head_repository: { full_name: repo },
    head_branch: `release/dev-${sha}`, head_sha: sha,
};
const pr = {
    number: 17915, state: 'OPEN', isDraft: false, reviewDecision: 'APPROVED',
    // GitHub clears autoMergeRequest once the PR enters the merge queue.
    autoMergeRequest: null,
    headRefName: `release/dev-${sha}`, headRefOid: sha,
};
const entry = { state: 'AWAITING_CHECKS', position: 1, enqueuedAt: '2027-01-01T23:13:23Z' };
const now = Date.parse('2027-01-01T23:14:00Z');

test('only a successful same-repository release review run is eligible', () => {
    assert.equal(releaseRun(run, repo), true);
    assert.equal(releaseRun({ ...run, event: 'pull_request' }, repo), false);
    assert.equal(releaseRun({ ...run, head_repository: { full_name: 'someone/fork' } }, repo), false);
    assert.equal(releaseRun({ ...run, head_sha: 'b'.repeat(40) }, repo), false);
});

test('refresh only the first approved entry missing a merge-group run', () => {
    assert.equal(shouldRefresh(pr, entry, [], now), true);
    assert.equal(shouldRefresh(pr, entry, [], now - 8_000), false);
    assert.equal(shouldRefresh(pr, { ...entry, position: 2 }, [], now), false);
    assert.equal(shouldRefresh({ ...pr, reviewDecision: 'REVIEW_REQUIRED' }, entry, [], now), false);
    assert.equal(shouldRefresh(pr, entry, [{
        head_branch: 'gh-readonly-queue/main/pr-17915-example',
        created_at: '2027-01-01T23:13:30Z',
    }], now), false);
    assert.equal(shouldRefresh(pr, entry, [{
        head_branch: 'gh-readonly-queue/main/pr-17915-previous',
        created_at: '2027-01-01T23:12:00Z',
    }], now), true);
});
