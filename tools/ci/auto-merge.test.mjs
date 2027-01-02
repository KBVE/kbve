import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

import { blocker, candidates, ON_DEV, overlap } from './auto-merge.mjs';

const REPO = 'KBVE/kbve';
const pr = (over = {}) => ({
    number: 1,
    draft: false,
    user: { id: 6305767, login: 'jStevie' },
    base: { ref: 'dev' },
    head: { sha: 'a', repo: { full_name: REPO } },
    ...over,
});
const run = (over = {}) => ({
    name: 'CI',
    path: '.github/workflows/ci.yml',
    event: 'pull_request',
    head_sha: 'a',
    run_number: 1,
    status: 'completed',
    conclusion: 'success',
    actor: { id: 6305767 },
    ...over,
});
const other = (over = {}) => run({ name: 'Windows', path: '.github/workflows/windows.yml', ...over });

test('a completed workflow only revisits PRs at its head; a scheduled run revisits all', () => {
    const prs = [pr(), pr({ number: 2, head: { sha: 'b', repo: { full_name: REPO } } })];
    assert.deepEqual(candidates(prs, 'a'), [prs[0]]);
    assert.deepEqual(candidates(prs, 'gone'), []);
    assert.deepEqual(candidates(prs, ''), prs);
});

test('a green pull request by a maintainer merges', () => {
    assert.equal(blocker(pr(), [run(), other({ conclusion: 'skipped' })], REPO), null);
});

test('the account id decides, not the login', () => {
    assert.match(blocker(pr({ user: { id: 1, login: 'jStevie' } }), [run()], REPO), /author/);
    assert.equal(blocker(pr({ user: { id: 5642609, login: 'renamed' } }), [run()], REPO), null);
});

test('a push by someone else stops it', () => {
    assert.match(blocker(pr(), [run({ actor: { id: 1 } })], REPO), /last push/);
});

test('drafts, forks and other base branches are left alone', () => {
    assert.match(blocker(pr({ draft: true }), [run()], REPO), /draft/);
    assert.match(blocker(pr({ base: { ref: 'main' } }), [run()], REPO), /dev/);
    assert.match(blocker(pr({ head: { sha: 'a', repo: { full_name: 'x/kbve' } } }), [run()], REPO), /fork/);
    assert.match(blocker(pr({ head: { sha: 'a', repo: null } }), [run()], REPO), /fork/);
});

test('every workflow has to finish and pass, not only CI', () => {
    assert.match(blocker(pr(), [run(), other({ conclusion: 'failure' })], REPO), /Windows: failure/);
    assert.match(blocker(pr(), [run(), other({ status: 'in_progress', conclusion: null })], REPO), /still running/);
    assert.match(blocker(pr(), [run({ conclusion: 'cancelled' })], REPO), /cancelled/);
    assert.match(blocker(pr(), [run({ conclusion: 'skipped' })], REPO), /CI: skipped/);
});

test('checks have to be from the last commit', () => {
    assert.match(blocker(pr(), [], REPO), /has not run/);
    assert.match(blocker(pr(), [run({ head_sha: 'b' })], REPO), /has not run/);
    assert.match(blocker(pr(), [run({ event: 'push' })], REPO), /has not run/);
});

test('a live file that dev changed since the test stops a merge, other files do not', () => {
    const fleet = 'kube/agones/rareicon/manifests/fleet.yaml';
    assert.deepEqual(overlap([fleet, 'README.md'], [fleet, 'README.md']), [fleet]);
    assert.deepEqual(overlap(['.github/workflows/ci.yml'], ['.github/workflows/ci.yml']), ['.github/workflows/ci.yml']);
    assert.deepEqual(overlap(['pnpm-lock.yaml', fleet], ['pnpm-lock.yaml', 'kube/other.yaml']), []);
});

test('the newest run of a workflow counts', () => {
    const old = run({ conclusion: 'failure' });
    const fresh = run({ run_number: 2 });
    assert.equal(blocker(pr(), [fresh, old], REPO), null);
    assert.match(blocker(pr(), [run(), run({ run_number: 2, conclusion: 'failure' })], REPO), /failure/);
});

test('a merge starts every workflow that a push to dev would', () => {
    const dir = new URL('../../.github/workflows/', import.meta.url);
    const onDev = readdirSync(dir).filter((f) => {
        const push = readFileSync(new URL(f, dir), 'utf8').match(/^    push:\n((?: {8}.*\n)*)/m)?.[1] ?? '';
        return /branches: *\[[^\]]*\bdev\b|^ +- *['"]?dev\b/m.test(push);
    });
    assert.deepEqual(onDev.sort(), [...ON_DEV].sort());
});
