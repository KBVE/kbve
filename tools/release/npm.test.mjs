import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { entriesOf, parseList, publicManifest } from './npm.mjs';

const pkg = (more = {}) => ({
    name: '@kbve/a',
    version: '1.0.0',
    private: true,
    exports: { '.': './src/index.ts', './state/auth': { types: './src/auth.ts', import: './src/auth.ts' } },
    scripts: { build: 'x' },
    devDependencies: { vitest: 'catalog:' },
    ...more,
});

test('every export becomes an entry, whichever way it is written', () => {
    assert.deepEqual(entriesOf(pkg()).map((e) => [e.name, e.source]), [['index', './src/index.ts'], ['state/auth', './src/auth.ts']]);
});

test('the public manifest points at the build and keeps nothing of the workspace', () => {
    const out = publicManifest(pkg({ dependencies: { zod: 'catalog:', vite: 'catalog:', marked: '^18.0.0' } }), { zod: '^4.5.4', vite: '8.4.6' });
    assert.deepEqual(out.exports['./state/auth'], { types: './dist/state/auth.d.ts', default: './dist/state/auth.js' });
    assert.deepEqual(out.dependencies, { zod: '^4.5.4', vite: '^8.4.6', marked: '^18.0.0' });
    assert.deepEqual([out.private, out.scripts, out.devDependencies], [undefined, undefined, undefined]);
    assert.throws(() => publicManifest(pkg({ dependencies: { gone: 'catalog:' } }), {}), /gone is not in the catalog/);
});

test('a workspace package is bundled, so what it needs is needed here', () => {
    const members = new Map([['@kbve/b', { dependencies: { zod: 'catalog:', '@kbve/c': 'workspace:*' } }], ['@kbve/c', { dependencies: { clsx: '^2.0.0', '@kbve/b': 'workspace:*' } }]]);
    const out = publicManifest(pkg({ dependencies: { '@kbve/b': 'workspace:*' } }), { zod: '^4.5.4' }, members);
    assert.deepEqual(out.dependencies, { zod: '^4.5.4', clsx: '^2.0.0' });
    assert.throws(() => publicManifest(pkg({ dependencies: { '@kbve/x': 'workspace:*' } }), {}), /not in packages/);
});

test('the workflow offers exactly the listed packages', () => {
    const list = parseList(readFileSync(new URL('npm.txt', import.meta.url), 'utf8'));
    const workflow = readFileSync(new URL('../../.github/workflows/publish-npm.yml', import.meta.url), 'utf8');
    assert.deepEqual(/options: \[(.*)\]/.exec(workflow)[1].split(', '), list);
});
