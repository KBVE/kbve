import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import test from 'node:test';

test('Claude SessionStart emits bootstrap context without frontmatter', () => {
  const hook = resolve(import.meta.dirname, '../../hooks/run-hook.cmd');
  const result = JSON.parse(execFileSync(hook, ['session-start'], { encoding: 'utf8' }));
  assert.equal(result.hookSpecificOutput.hookEventName, 'SessionStart');
  assert.match(result.hookSpecificOutput.additionalContext, /KBVE issue workflow/);
  assert.doesNotMatch(result.hookSpecificOutput.additionalContext, /^---/);
});
