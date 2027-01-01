import assert from 'node:assert/strict';
import { test } from 'node:test';

import { compileTargets } from './compile-targets.mjs';

test('the Rust lints and tests of moved folders, one project a line', () => {
    const rust = { toolchains: ['rust'] };
    const projects = [
        { id: 'web', source: 'apps/web' },
        { id: 'jedi', source: 'crates/jedi' },
        { id: 'old', source: 'apps/old' },
        { id: 'deep', source: 'apps/game/server' },
    ];
    const tasks = {
        web: { test: { toolchains: ['node'] } },
        jedi: { test: rust, lint: rust, format: rust, build: rust },
        old: { test: rust },
        deep: { test: rust },
    };
    assert.deepEqual(compileTargets(projects, tasks, ['crates/jedi', 'apps/web', 'apps/game/']), [
        ['deep:test'],
        ['jedi:lint', 'jedi:test'],
    ]);
});
