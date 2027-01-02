import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { indexPath, parseList, problems, statuses, versionsIn } from './crates.mjs';

const crate = (name, ...dependencies) => ({
    name,
    version: '0.2.0',
    publish: null,
    dependencies: dependencies.map((d) => (typeof d === 'string' ? { name: d, path: `/${d}`, kind: null } : d)),
});
const states = (list, packages, out) => statuses(list, packages, new Map(Object.entries(out))).map((r) => r.state);

test('a listed crate has to exist, be public and come after what it needs', () => {
    const packages = [crate('a'), crate('b', 'a'), { ...crate('closed'), publish: [] }];
    assert.deepEqual(problems(['a', 'b'], packages), []);
    assert.equal(problems(['b', 'a'], packages).length, 1);
    assert.equal(problems(['b'], packages).length, 1);
    assert.equal(problems(['closed'], packages).length, 1);
    assert.equal(problems(['gone'], packages).length, 1);
});

test('a dev dependency or one from the registry is not waited for', () => {
    const packages = [crate('a', { name: 'b', path: '/b', kind: 'dev' }, { name: 'serde', kind: null }), crate('b')];
    assert.deepEqual(problems(['a'], packages), []);
});

test('a crate waits until what it needs is out', () => {
    const packages = [crate('a'), crate('b', 'a')];
    assert.deepEqual(states(['a', 'b'], packages, { a: ['0.1.0'], b: [] }), ['ready', 'waiting']);
    assert.deepEqual(states(['a', 'b'], packages, { a: ['0.1.0', '0.2.0'], b: [] }), ['out', 'ready']);
});

test('the workflow offers the listed crates, in their order', () => {
    const list = parseList(readFileSync(new URL('crates.txt', import.meta.url), 'utf8'));
    const workflow = readFileSync(new URL('../../.github/workflows/publish-crates.yml', import.meta.url), 'utf8');
    const options = workflow.match(/options: \[(.*)\]/)[1].split(',').map((o) => o.trim());
    assert.deepEqual(options, list);
});

test('a crate is looked up where the index keeps it', () => {
    assert.deepEqual(['q', 'ab', 'unr', 'holy', 'kbve-proto'].map(indexPath), ['1/q', '2/ab', '3/u/unr', 'ho/ly/holy', 'kb/ve/kbve-proto']);
});

test('the index lists one version a line', () => {
    assert.deepEqual(versionsIn('{"vers":"0.1.0"}\n{"vers":"0.1.1","yanked":true}\n'), ['0.1.0', '0.1.1']);
});
