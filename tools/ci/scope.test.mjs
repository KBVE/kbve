import assert from 'node:assert/strict';
import { test } from 'node:test';

import { changedProjects, reach, sameOutsidePackages, scope } from './scope.mjs';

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

const lock = (version, ...dependencies) => `version = 4

[[package]]
name = "a"
version = "0.1.0"
dependencies = [${dependencies.map((d) => `"${d}"`)}]

[[package]]
name = "serde"
version = "${version}"
source = "registry+https://github.com/rust-lang/crates.io-index"
`;

test('a lockfile is local when only our own crates changed in it', () => {
    assert.ok(sameOutsidePackages(lock('1.0.1'), lock('1.0.1', 'serde')));
    assert.ok(!sameOutsidePackages(lock('1.0.1'), lock('1.0.2')));
});

test('a local lockfile change follows the crate and what is built on it', () => {
    const moved = [
        project('root', '.'),
        project('a', 'crates/a'),
        project('b', 'crates/b', 'a'),
        project('c', 'crates/c', 'b'),
        project('other', 'crates/other'),
        project('site', 'packages/site'),
    ];
    const run = (lockIsLocal, ...changedFiles) =>
        scope({
            affected: moved.map((p) => p.id),
            projects: moved,
            changedFiles,
            current: ['crates/', 'packages/'],
            lockIsLocal,
        }).keep;
    assert.deepEqual(run(true, 'Cargo.lock', 'crates/a/src/lib.rs'), ['root', 'a', 'b', 'c']);
    const all = moved.map((p) => p.id);
    assert.deepEqual(run(true, 'Cargo.lock'), all);
    assert.deepEqual(run(false, 'Cargo.lock', 'crates/a/src/lib.rs'), all);
    assert.deepEqual(run(true, 'Cargo.lock', 'Cargo.toml', 'crates/a/src/lib.rs'), all);
});

test('what is built on a changed project is found at any depth', () => {
    const changed = changedProjects(projects, ['crates/moved/src/lib.rs', 'README.md']);
    assert.deepEqual([...changed], ['moved']);
    assert.deepEqual([...reach(projects, changed)].sort(), ['far', 'moved', 'old-game', 'user']);
});
