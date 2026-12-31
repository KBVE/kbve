import assert from 'node:assert/strict';
import { test } from 'node:test';

import { cargoImpact, changedProjects, deciding, reach, scope } from './scope.mjs';

const project = (id, source, ...dependencies) => ({ id, source, dependencies });
const projects = [
    project('root', '.'),
    project('moved', 'crates/moved'),
    project('user', 'crates/user', 'moved'),
    project('far', 'apps/far', 'user'),
    project('game', 'apps/game'),
    project('old-game', 'apps/old-game', 'moved'),
    project('game-web', 'apps/game/web'),
];
const affected = projects.map((p) => p.id);
const keep = (...changedFiles) =>
    scope({ affected, projects, changedFiles, current: ['crates/moved'] }).keep;

test('a lockfile alone checks the root and what has moved', () => {
    assert.deepEqual(keep('Cargo.lock'), ['root', 'moved']);
});

test('a moved project brings its direct users, not theirs', () => {
    assert.deepEqual(keep('crates/moved/src/lib.rs'), ['root', 'moved', 'user']);
});

test('an old project is checked when its own folder changes, without its users', () => {
    assert.deepEqual(keep('crates/user/src/lib.rs'), ['root', 'moved', 'user']);
});

test('a file belongs to the deepest project, and a folder name is matched whole', () => {
    assert.deepEqual(keep('apps/game/web/a.ts'), ['root', 'moved', 'game-web']);
    assert.deepEqual(keep('apps/game-extra/a.ts'), ['root', 'moved']);
});

test('an old project inside a moved folder is still old, unless the folder ends in a slash', () => {
    const pick = (current) => scope({ affected, projects, changedFiles: ['Cargo.lock'], current }).keep;
    assert.deepEqual(pick(['apps/game']), ['root', 'game']);
    assert.deepEqual(pick(['apps/game/']), ['root', 'game', 'game-web']);
});

test('what is left out is reported, and an unknown project is checked', () => {
    const r = scope({
        affected: ['game', 'mystery'],
        projects,
        changedFiles: ['Cargo.lock'],
        current: [],
    });
    assert.deepEqual(r, { keep: ['mystery'], skipped: ['game'] });
});

test('an old game is left out when a moved crate it uses changes', () => {
    assert.ok(!keep('crates/moved/src/lib.rs').includes('old-game'));
    assert.ok(keep('apps/old-game/src/main.rs').includes('old-game'));
});

test('the lists every project is in do not decide what is checked', () => {
    const code = ['crates/a/src/lib.rs', 'crates/b/Cargo.toml'];
    const lists = ['Cargo.lock', 'Cargo.toml', 'pnpm-lock.yaml', 'pnpm-workspace.yaml'];
    assert.deepEqual(deciding([...lists, 'apps/c/Cargo.workspace.toml', ...code]), code);
});

test('a change to dependencies alone is checked in full', () => {
    const files = ['Cargo.lock', 'crates/a/Cargo.toml', 'apps/c/Cargo.workspace.toml'];
    assert.deepEqual(deciding(files), files);
    assert.deepEqual(deciding(['Cargo.lock']), ['Cargo.lock']);
});

test('what is built on a changed project is found at any depth', () => {
    const changed = changedProjects(projects, ['crates/moved/src/lib.rs', 'README.md']);
    assert.deepEqual([...changed], ['moved']);
    assert.deepEqual([...reach(projects, changed)].sort(), ['far', 'moved', 'old-game', 'user']);
});

const manifest = ({ members = '"crates/*"', serde = '"1.0"', extra = '' } = {}) => `
[workspace]
members = [
    ${members}, # a comment
]

[workspace.dependencies]
serde = ${serde}
tokio = { version = "1", features = [
    "rt",
] }
${extra}`;

const registry = 'registry+https://example.invalid/index';
const lock = (...packages) =>
    'version = 4\n' +
    packages
        .map(([name, version, dependencies = [], source]) =>
            [
                '\n[[package]]',
                `name = "${name}"`,
                `version = "${version}"`,
                ...(source ? [`source = "${source}"`] : []),
                `dependencies = [${dependencies.map((d) => `"${d}"`).join(', ')}]\n`,
            ].join('\n'),
        )
        .join('');
const packages = ({ serde = '1.0.0', core = '1.0.0' } = {}) => [
    ['uses-serde', '0.1.0', ['serde']],
    ['on-top', '0.1.0', ['uses-serde']],
    ['other', '0.1.0', ['tokio']],
    ['serde', serde, ['serde_core'], registry],
    ['serde_core', core, [], registry],
    ['tokio', '1.0.0', [], registry],
];
const crates = ['uses-serde', 'on-top', 'other', 'new'];
const source = 'crates/unrelated/src/lib.rs';

// `base` and `head` are what each end holds where it differs from the default.
function impact(base = {}, head = {}, files = ['Cargo.toml', 'Cargo.lock', source]) {
    const at = (end) => (file) => {
        if (file === 'Cargo.toml') return end.manifest ?? manifest();
        if (file === 'Cargo.lock') return end.lock ?? lock(...packages());
        return `[package]\nauthors = ["a"]\nname = "${file.split('/')[1]}"\n`;
    };
    return cargoImpact({
        files,
        projects: crates.map((c) => project(c, `crates/${c}`)),
        manifests: crates.map((c) => `crates/${c}/Cargo.toml`),
        before: at(base),
        after: at(head),
    });
}

test('a new member, with its dependencies, stays narrow', () => {
    const head = {
        manifest: manifest({ members: '"crates/*", "tools/new"', extra: 'fresh = "2"' }),
        lock: lock(
            ...packages(),
            ['new', '0.1.0', ['fresh', 'serde']],
            ['fresh', '2.0.0', [], registry],
        ),
    };
    const r = impact({}, head, ['Cargo.toml', 'Cargo.lock', 'crates/new/src/lib.rs']);
    assert.deepEqual(r, { files: ['crates/new/src/lib.rs'], ids: ['new'], full: false });
});

test('a requirement or feature edit reaches its users without a lockfile change', () => {
    for (const serde of ['"1.0.1"', '{ version = "1.0", features = ["derive"] }']) {
        const r = impact({}, { manifest: manifest({ serde }) }, ['Cargo.toml', source]);
        assert.deepEqual(r, { files: [source], ids: ['uses-serde'], full: false });
    }
});

test('a mixed workspace dependency edit retains current consumers and their dependents', () => {
    const r = impact({}, { manifest: manifest({ serde: '"1.0.1"' }) }, ['Cargo.toml', source]);
    const graph = [
        project('unrelated', 'crates/unrelated'),
        project('uses-serde', 'crates/uses-serde'),
        project('on-top', 'crates/on-top', 'uses-serde'),
        project('other', 'crates/other'),
    ];
    const affected = [...reach(graph, [...changedProjects(graph, r.files), ...r.ids])];
    const selected = scope({ affected, projects: graph, changedFiles: r.files, current: crates.map((c) => `crates/${c}`) });
    assert.deepEqual(selected.keep.sort(), ['on-top', 'unrelated', 'uses-serde']);
});

test('a lockfile change reaches what is built from the package, however deep', () => {
    const head = { lock: lock(...packages({ core: '1.0.1' })) };
    assert.deepEqual(impact({}, head, ['Cargo.lock', source]).ids, ['uses-serde', 'on-top']);
});

test('a second version that only renames a lockfile entry reaches no existing user', () => {
    const two = packages().map(([name, v, deps, src]) => [
        name,
        v,
        name === 'uses-serde' ? ['serde 1.0.0'] : deps,
        src,
    ]);
    const head = { lock: lock(...two, ['new', '0.1.0', ['serde 2.0.0']], ['serde', '2.0.0', [], registry]) };
    assert.deepEqual(impact({}, head).ids, ['new']);
});

test('a git dependency reference without its resolved revision still finds its users', () => {
    const repo = 'git+https://example.invalid/repo?branch=main';
    const old = lock(['uses-serde', '0.1.0', [`dep 1.0.0 (${repo})`]], ['dep', '1.0.0', [], `${repo}#abc`]);
    const updated = lock(['uses-serde', '0.1.0', [`dep 1.0.0 (${repo})`]], ['dep', '1.0.0', [], `${repo}#def`]);
    assert.deepEqual(impact({ lock: old }, { lock: updated }, ['Cargo.lock', source]).ids, ['uses-serde']);
});

test('what any member may inherit, or cannot be read or placed, checks everything', () => {
    const all = { files: [source, 'Cargo.toml', 'Cargo.lock'], ids: [], full: true };
    assert.deepEqual(impact({}, { manifest: manifest({ extra: '[profile.dev]\nopt-level = 2' }) }), all);
    const stray = { lock: lock(...packages(), ['nowhere', '0.1.0', ['serde']]) };
    assert.deepEqual(impact({}, stray), all);
    assert.throws(() => impact({}, { lock: 'version = 4\n' }), /no packages/);
    assert.throws(() => impact({}, { lock: `${lock(...packages())}\n[metadata]\nvalue = "x"\n` }), /unsupported/);
    assert.throws(() => impact({}, { lock: lock(...packages()).replace('name = "serde"', 'name = "serde"\nreplace = "x"') }), /unsupported/);
});
