import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import { currentFolders, parseCurrent, parseMembers } from './current.mjs';

test('the list ignores comments and blank lines', () => {
    assert.deepEqual(parseCurrent('# a\n\ndocker/\n tools/x \n'), ['docker/', 'tools/x']);
});

test('members stop at the next key', () => {
    const text = "# c\npackages:\n    - 'packages/a'\n    # note\n    - packages/b\n\ncatalog:\n    - 'no'\n";
    assert.deepEqual(parseMembers(text), ['packages/a', 'packages/b']);
    assert.throws(() => parseMembers('catalog:\n'));
});

test('a crate counts once its version.toml says publish, unless it is taken out', () => {
    const root = mkdtempSync(join(tmpdir(), 'current-'));
    const write = (path, text) => {
        mkdirSync(join(root, path, '..'), { recursive: true });
        writeFileSync(join(root, path), text);
    };
    write('crates/moved/version.toml', 'version = "0.1.0"\npublish = false\n');
    write('crates/old/version.toml', 'version = "0.1.0"\n');
    write('crates/bare/Cargo.toml', '');
    write('pnpm-workspace.yaml', "packages:\n    - 'packages/a'\n");
    write('crates/kept/version.toml', 'publish = true\n');
    write('tools/ci/current.txt', 'docker/\n!crates/kept\n');
    assert.deepEqual(currentFolders(root), ['crates/moved', 'docker/', 'packages/a']);
});
