import assert from 'node:assert/strict';
import { test } from 'node:test';

import { moves } from './image-moves.mjs';

const old = '      image: registry.gitlab.com/kbve/workspace/rareicon-server:0.1.110\n';

test('the same version from another registry is refused', () => {
    assert.deepEqual(moves(old, old.replace('registry.gitlab.com/kbve/workspace', 'ghcr.io/kbve/kbve')), [
        { from: 'registry.gitlab.com/kbve/workspace/rareicon-server:0.1.110', to: 'ghcr.io/kbve/kbve/rareicon-server:0.1.110' },
    ]);
});

test('a new version may come from another registry', () => {
    assert.deepEqual(moves(old, '      image: "ghcr.io/kbve/kbve/rareicon-server:0.1.111"\n'), []);
});

test('an unchanged, a new and a bumped image pass', () => {
    assert.deepEqual(moves(old, old), []);
    assert.deepEqual(moves('', old), []);
    assert.deepEqual(moves(old, old.replace('0.1.110', '0.1.111')), []);
});

test('a list item and a port in the registry are read', () => {
    assert.equal(moves('- image: a:5000/x/relay:1\n', '- image: b/x/relay:1\n').length, 1);
});
