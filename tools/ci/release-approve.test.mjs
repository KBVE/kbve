import assert from 'node:assert/strict';
import { test } from 'node:test';

import { commitBlocker, releaseBlocker } from './release-approve.mjs';

const ME = 5599058;
const commit = { oid: 'a'.repeat(40), parents: { totalCount: 1 }, signature: { isValid: true, signer: { login: 'web-flow' } } };
const authors = (...ids) => ({ commit: { authors: { totalCount: ids.length, nodes: ids.map((id) => ({ user: id && { databaseId: id } })) } } });
const pr = (over = {}) => ({
    number: 7,
    author: { login: 'h0lybyte', databaseId: ME },
    isCrossRepository: false,
    headRefOid: 'b',
    commits: { totalCount: 1, nodes: [authors(ME)] },
    ...over,
});
const runs = [{ head_sha: 'b', actor: { id: ME } }];

test("the owner's own merged pull request passes", () => {
    assert.equal(commitBlocker(commit, pr(), runs), null);
});

test('a commit GitHub did not make from a pull request waits', () => {
    assert.match(commitBlocker({ ...commit, parents: { totalCount: 2 } }, pr(), runs), /merge commit/);
    assert.match(commitBlocker({ ...commit, signature: null }, pr(), runs), /not made by merging/);
    assert.match(commitBlocker({ ...commit, signature: { isValid: true, signer: { login: 'h0lybyte' } } }, pr(), runs), /not made by merging/);
    assert.match(commitBlocker(commit, undefined, []), /no pull request/);
});

test("anyone else's work waits", () => {
    assert.match(commitBlocker(commit, pr({ author: { login: 'h0lybyte', databaseId: 1 } }), runs), /is by/);
    assert.match(commitBlocker(commit, pr({ author: null }), runs), /unknown account/);
    assert.match(commitBlocker(commit, pr({ isCrossRepository: true }), runs), /fork/);
    assert.match(commitBlocker(commit, pr({ commits: { totalCount: 2, nodes: [authors(ME), authors(ME, 2)] } }), runs), /someone else/);
    assert.match(commitBlocker(commit, pr({ commits: { totalCount: 1, nodes: [authors(null)] } }), runs), /someone else/);
    assert.match(commitBlocker(commit, pr(), [...runs, { head_sha: 'c', actor: { id: 2 } }]), /pushed to by someone else/);
});

test('what cannot be read in full waits', () => {
    assert.match(commitBlocker(commit, pr({ commits: { totalCount: 101, nodes: [authors(ME)] } }), runs), /too many commits/);
    assert.match(commitBlocker(commit, pr(), []), /no run/);
    assert.match(commitBlocker(commit, pr(), [{ head_sha: 'c', actor: { id: ME } }]), /no run/);
});

test('only an untouched release of this repository is approved', () => {
    const release = (over = {}, head = {}) => ({
        user: { id: 41898282 },
        base: { ref: 'main' },
        head: { ref: 'release/dev-abc', sha: 'abc', repo: { full_name: 'KBVE/kbve' }, ...head },
        draft: false,
        ...over,
    });
    assert.equal(releaseBlocker(release(), 'KBVE/kbve'), null);
    assert.match(releaseBlocker(release({ user: { id: ME } }), 'KBVE/kbve'), /not opened by/);
    assert.match(releaseBlocker(release({}, { sha: 'def' }), 'KBVE/kbve'), /moved/);
    assert.match(releaseBlocker(release({}, { repo: null }), 'KBVE/kbve'), /not a release/);
    assert.match(releaseBlocker(release({ base: { ref: 'dev' } }), 'KBVE/kbve'), /not a release/);
    assert.equal(releaseBlocker(release({ draft: true }), 'KBVE/kbve'), 'draft');
});
