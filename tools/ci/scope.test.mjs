import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseCurrent, scope } from './scope.mjs';

const project = (id, source, ...dependencies) => ({ id, source, dependencies });
const projects = [
    project('root', '.'),
    project('moved', 'crates/moved'),
    project('user', 'crates/user', 'moved'),
    project('far', 'apps/far', 'user'),
    project('game', 'apps/game'),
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

test('what is left out is reported, and an unknown project is checked', () => {
    const r = scope({
        affected: ['game', 'mystery'],
        projects,
        changedFiles: ['Cargo.lock'],
        current: [],
    });
    assert.deepEqual(r, { keep: ['mystery'], skipped: ['game'] });
});

test('the list ignores comments and blank lines', () => {
    assert.deepEqual(parseCurrent('# a\n\ndocker/\n crates/x \n'), ['docker/', 'crates/x']);
});
