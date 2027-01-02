import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { entriesOf, examplesIn, missingFiles, parseList, pointAtWorkers, publicManifest } from './npm.mjs';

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

test('a worker is pointed at by the file it is built to', () => {
    const workers = new Map();
    const code = "import ws from './lib/ws-worker?worker&url';\nconst b = new URL('./mod/b.worker.ts', import.meta.url).href;";
    assert.equal(
        pointAtWorkers(code, '/p/src/index.ts', workers),
        "const ws = new URL('./workers/ws-worker.js', import.meta.url).href;\nconst b = new URL('./workers/b.worker.js', import.meta.url).href;",
    );
    assert.deepEqual([...workers], [['ws-worker', '/p/src/lib/ws-worker.ts'], ['b.worker', '/p/src/mod/b.worker.ts']]);
    assert.throws(() => pointAtWorkers("import x from './other/ws-worker?worker&url';", '/p/src/index.ts', workers), /two workers/);
});

test('the examples of a README are its ts and tsx blocks', () => {
    const readme = '# A\n\n```bash\nnpm i\n```\n\n```ts\nlet a = 1;\n```\n\n```tsx\n<a />;\n```\n';
    assert.deepEqual(examplesIn(readme), [{ file: 'readme-1.ts', code: 'let a = 1;\n' }, { file: 'readme-2.tsx', code: '<a />;\n' }]);
});

test('a file the build asks for and did not write is found', () => {
    const files = { 'dist/a.js': "import { x } from './b.js';\nnew URL('./w/c.js', import.meta.url);\nawait import('./d.js');", 'dist/b.js': '' };
    assert.deepEqual(missingFiles(new Map(Object.entries(files))), ['dist/a.js asks for dist/w/c.js', 'dist/a.js asks for dist/d.js']);
});

test('the workflow offers exactly the listed packages', () => {
    const list = parseList(readFileSync(new URL('npm.txt', import.meta.url), 'utf8'));
    const workflow = readFileSync(new URL('../../.github/workflows/publish-npm.yml', import.meta.url), 'utf8');
    assert.deepEqual(/options: \[(.*)\]/.exec(workflow)[1].split(', '), list);
});
