import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { canonicalize, digest } from '../../lib/canonicalize.mjs';
import { loadDocs, loadProjects, resolveReferences } from '../../lib/docs.mjs';
import { validateGraph } from '../../lib/graph.mjs';
import { parseMarker } from '../../lib/identity.mjs';
import { readPlan, validatePlan } from '../../lib/plan.mjs';
import { renderPlan } from '../../lib/render.mjs';

const toolRoot = resolve(import.meta.dirname, '../..');
const repoRoot = resolve(toolRoot, '../../..');
const fixture = resolve(toolRoot, 'tests/fixtures/minimal-plan.json');

test('minimal plan validates against current Moon inventory', () => {
  assert.deepEqual(validatePlan(readPlan(fixture), { projects: loadProjects(repoRoot) }), []);
});

test('unknown fields and dependency cycles fail validation', () => {
  const plan = readPlan(fixture);
  plan.issues[0].surprise = true;
  plan.issues[0].dependsOn = ['schema-renderer'];
  plan.issues[1].dependsOn = ['parent'];
  const errors = validatePlan(plan, { projects: loadProjects(repoRoot) });
  assert(errors.some((error) => error.includes('unknown field surprise')));
  assert(errors.some((error) => error.includes('dependency cycle')));
});

test('canonical digest ignores object key order', () => {
  assert.equal(canonicalize({ b: 2, a: 1 }), canonicalize({ a: 1, b: 2 }));
  assert.equal(digest({ b: 2, a: 1 }), digest({ a: 1, b: 2 }));
});

test('renderer emits verified KBVE references and a parseable marker', () => {
  const plan = readPlan(fixture);
  const preview = renderPlan(plan, loadDocs(repoRoot), loadProjects(repoRoot));
  assert.match(preview.approvedDigest, /^sha256:[0-9a-f]{64}$/);
  assert(preview.issues[0].references.some((ref) => ref.url === 'https://kbve.com/graph/'));
  assert.equal(parseMarker(preview.issues[1].body).key, 'schema-renderer');
});

test('path topics use only slugs present in docs index', () => {
  const docs = loadDocs(repoRoot);
  const issue = readPlan(fixture).issues[1];
  issue.scope.paths = ['crates/jedi/src/lib.rs', 'web/component.tsx'];
  const { references } = resolveReferences(issue, docs, loadProjects(repoRoot));
  assert(references.some((ref) => ref.url === 'https://kbve.com/application/rust/'));
  assert(references.some((ref) => ref.url === 'https://kbve.com/application/javascript/'));
});

test('graph validator rejects missing dependency nodes', () => {
  const issues = readPlan(fixture).issues;
  issues[1].dependsOn = ['missing'];
  assert(validateGraph(issues).some((error) => error.includes('unknown dependency missing')));
});
