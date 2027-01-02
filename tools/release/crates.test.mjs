import assert from 'node:assert/strict';
import { test } from 'node:test';

import { indexPath, plan, versionsIn } from './crates.mjs';

const crate = (name, publish, ...dependencies) => ({
    name,
    publish,
    dependencies: dependencies.map((d) => (typeof d === 'string' ? { name: d, path: `/${d}`, kind: null } : d)),
});

test('a private crate is never planned', () => {
    const { ready, held } = plan([crate('open', null), crate('closed', [])]);
    assert.deepEqual(ready.map((p) => p.name), ['open']);
    assert.equal(held.size, 0);
});

test('what needs a private crate is held back, at any depth and in any order', () => {
    const { ready, held } = plan([crate('top', null, 'middle'), crate('middle', null, 'closed'), crate('closed', [])]);
    assert.deepEqual(ready, []);
    assert.deepEqual([...held], [['middle', 'closed'], ['top', 'middle']]);
});

test('a dev dependency or one from the registry holds nothing back', () => {
    const dev = { name: 'closed', path: '/closed', kind: 'dev' };
    const registry = { name: 'serde', kind: null };
    assert.equal(plan([crate('open', null, dev, registry), crate('closed', [])]).held.size, 0);
});

test('a crate is looked up where the index keeps it', () => {
    assert.deepEqual(['q', 'ab', 'unr', 'holy', 'kbve-proto'].map(indexPath), ['1/q', '2/ab', '3/u/unr', 'ho/ly/holy', 'kb/ve/kbve-proto']);
});

test('the index lists one version a line', () => {
    assert.deepEqual(versionsIn('{"vers":"0.1.0"}\n{"vers":"0.1.1","yanked":true}\n'), ['0.1.0', '0.1.1']);
});
