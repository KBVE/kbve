import assert from 'node:assert/strict';
import { test } from 'node:test';

import { changedProjects, deciding, reach, scope } from './scope.mjs';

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
