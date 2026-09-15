import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';

const corpus = JSON.parse(readFileSync(resolve(import.meta.dirname, 'scenarios.json')));

test('shared behavior corpus applies to Claude and Codex', () => {
  assert.deepEqual(corpus.runtimes, ['claude', 'codex']);
  assert(corpus.scenarios.length >= 6);
  assert.equal(new Set(corpus.scenarios.map((scenario) => scenario.id)).size, corpus.scenarios.length);
});

test('every behavior scenario declares positive and negative invariants', () => {
  for (const scenario of corpus.scenarios) {
    assert(scenario.prompt.length > 5);
    assert(scenario.requires.length > 0, `${scenario.id} needs required behavior`);
    assert(scenario.forbids.length > 0, `${scenario.id} needs forbidden behavior`);
  }
});
