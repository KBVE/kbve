import assert from 'node:assert/strict';
import { test } from 'node:test';

import { describe } from './dev-to-main.mjs';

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
