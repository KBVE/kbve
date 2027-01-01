import assert from 'node:assert/strict';
import { test } from 'node:test';

import { describe, isReleasePR } from './dev-to-main.mjs';

test('an open release snapshot keeps its scope fixed', () => {
    assert.equal(isReleasePR({ headRefName: 'dev', isCrossRepository: false }), true);
    assert.equal(isReleasePR({ headRefName: 'release/dev-abc', isCrossRepository: false }), true);
    assert.equal(isReleasePR({ headRefName: 'release/dev-abc', isCrossRepository: true }), false);
    assert.equal(isReleasePR({ headRefName: 'feature/other', isCrossRepository: false }), false);
});

test('the title counts each kind, and the body lists them', () => {
    const { title, body } = describe([
        'fix(ci): a (#1)',
        'feat(droid): b (#2)',
        'fix!: c (#3)',
        'Merge something odd',
    ]);
    assert.equal(title, 'Release: 1 feature, 2 fixes, 1 other change → Main');
    assert.match(body, /### Features\n\n- feat\(droid\): b \(#2\)\n\n### Fixes\n\n- fix\(ci\): a \(#1\)\n- fix!: c \(#3\)/);
    assert.match(body, /### Other\n\n- Merge something odd/);
});
