import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { ciTask } from '../moon/ci-targets.mjs';

test('release-watch CI uses the offline check rather than the live watcher', () => {
    assert.equal(ciTask('release-watch', 'check'), false);
    assert.equal(ciTask('release-watch', 'check-offline'), true);
    assert.equal(ciTask('release-watch', 'test'), true);
    assert.equal(ciTask('release-watch', 'watch'), false);
    assert.equal(ciTask('another-project', 'check'), true);
    assert.equal(ciTask('chuckrpg-game', 'zone-test'), true);
    assert.equal(ciTask('kbve-web', 'server-test'), true);
    assert.equal(ciTask('another-project', 'check-offline'), false);
});
