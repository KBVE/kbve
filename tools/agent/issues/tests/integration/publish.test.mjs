import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { digest } from '../../lib/canonicalize.mjs';
import { loadDocs, loadProjects } from '../../lib/docs.mjs';
import { readPlan } from '../../lib/plan.mjs';
import { publishPlan } from '../../lib/publish.mjs';
import { renderPlan } from '../../lib/render.mjs';

const toolRoot = resolve(import.meta.dirname, '../..');
const repoRoot = resolve(toolRoot, '../../..');

class FakeStore {
  constructor() { this.issues = new Map(); this.calls = []; this.nextNumber = 200; this.failKey = null; }
  async preflight(input) {
    this.calls.push(['preflight', input]);
    if (this.preflightError) throw new Error(this.preflightError);
  }
  async findByIdentity(planId, key) { this.calls.push(['find', planId, key]); return this.issues.has(key) ? [this.issues.get(key)] : []; }
  async create(issue, options) {
    this.calls.push(['create', issue.key, options]);
    if (this.failKey === issue.key) throw new Error(`simulated failure for ${issue.key}`);
    const number = this.nextNumber++;
    const remote = { id: number + 1000, key: issue.key, number, url: `https://github.com/KBVE/kbve/issues/${number}`, title: issue.title, body: issue.body };
    this.issues.set(issue.key, remote);
    return remote;
  }
  async update(existing, issue) { this.calls.push(['update', issue.key]); return { ...existing, body: issue.body }; }
  async ensureProject(issue) {
    this.calls.push(['ensure-project', issue.key]);
    if (this.failProjectKey === issue.key) throw new Error(`simulated project failure for ${issue.key}`);
  }
  async ensureParent(parent, child) { this.calls.push(['ensure-parent', parent.key, child.key]); }
}

function setup() {
  const plan = readPlan(resolve(toolRoot, 'tests/fixtures/minimal-plan.json'));
  const preview = renderPlan(plan, loadDocs(repoRoot), loadProjects(repoRoot));
  return { plan, preview };
}

test('digest mismatch fails before preflight or writes', async () => {
  const { plan, preview } = setup();
  const store = new FakeStore();
  await assert.rejects(publishPlan({ plan, preview, approvedDigest: 'sha256:stale', store }), /digest mismatch/);
  assert.deepEqual(store.calls, []);
});

test('preflight failure prevents identity lookup and writes', async () => {
  const { plan, preview } = setup();
  const store = new FakeStore();
  store.preflightError = 'missing label';
  await assert.rejects(publishPlan({ plan, preview, approvedDigest: digest(plan), store }), /missing label/);
  assert.deepEqual(store.calls.map(([name]) => name), ['preflight']);
});

test('human-modified issue conflicts before any write', async () => {
  const { plan, preview } = setup();
  const store = new FakeStore();
  store.issues.set('parent', { id: 1, key: 'parent', number: 10, url: 'url', title: preview.issues[0].title, body: `${preview.issues[0].body}\nhuman edit` });
  await assert.rejects(publishPlan({ plan, preview, approvedDigest: digest(plan), store }), /existing issue was modified/);
  assert.equal(store.calls.some(([name]) => name === 'create' || name === 'update'), false);
});

test('human-modified title conflicts before any write', async () => {
  const { plan, preview } = setup();
  const store = new FakeStore();
  store.issues.set('parent', { id: 1, key: 'parent', number: 10, url: 'url', title: 'Human title', body: preview.issues[0].body });
  await assert.rejects(publishPlan({ plan, preview, approvedDigest: digest(plan), store }), /existing issue was modified/);
  assert.equal(store.calls.some(([name]) => name === 'create' || name === 'update'), false);
});

test('publisher creates parent before child with inherited policy', async () => {
  const { plan, preview } = setup();
  const store = new FakeStore();
  const receipt = await publishPlan({ plan, preview, approvedDigest: digest(plan), store, now: () => '2026-09-15T00:00:00Z' });
  assert.equal(receipt.result, 'complete');
  assert.deepEqual(receipt.issues.map((issue) => issue.operation), ['created', 'created']);
  const creates = store.calls.filter(([name]) => name === 'create');
  assert.equal(creates[0][1], 'parent');
  assert.equal(creates[1][2].parent.number, receipt.issues[0].number);
  assert.deepEqual(creates[1][2].labels.sort(), ['codex', 'todo']);
});

test('partial failure receipt is retry-safe and retry reuses parent', async () => {
  const { plan, preview } = setup();
  const store = new FakeStore();
  store.failKey = 'schema-renderer';
  let partial;
  await assert.rejects(async () => {
    try { await publishPlan({ plan, preview, approvedDigest: digest(plan), store }); }
    catch (error) { partial = error.receipt; throw error; }
  }, /simulated failure/);
  assert.equal(partial.result, 'partial');
  assert.deepEqual(partial.issues.map((issue) => issue.key), ['parent']);

  store.failKey = null;
  store.calls = [];
  const complete = await publishPlan({ plan, preview, approvedDigest: digest(plan), store });
  assert.deepEqual(complete.issues.map((issue) => issue.operation), ['unchanged', 'created']);
  assert.deepEqual(store.calls.filter(([name]) => name === 'create').map((call) => call[1]), ['schema-renderer']);
});

test('reused children have project and parent relationships reconciled', async () => {
  const { plan, preview } = setup();
  const store = new FakeStore();
  for (const issue of preview.issues) {
    store.issues.set(issue.key, {
      id: store.nextNumber + 1000,
      key: issue.key,
      number: store.nextNumber++,
      url: `https://github.com/KBVE/kbve/issues/${store.nextNumber}`,
      title: issue.title,
      body: issue.body,
    });
  }
  await publishPlan({ plan, preview, approvedDigest: digest(plan), store });
  assert(store.calls.some(([name, parent, child]) => name === 'ensure-parent' && parent === 'parent' && child === 'schema-renderer'));
  assert.equal(store.calls.filter(([name]) => name === 'ensure-project').length, 2);
});

test('project failure records creation and retry repairs project state', async () => {
  const { plan, preview } = setup();
  const store = new FakeStore();
  store.failProjectKey = 'parent';
  let partial;
  await assert.rejects(async () => {
    try { await publishPlan({ plan, preview, approvedDigest: digest(plan), store }); }
    catch (error) { partial = error.receipt; throw error; }
  }, /project failure/);
  assert.deepEqual(partial.issues.map(({ key, operation }) => [key, operation]), [['parent', 'created']]);

  store.failProjectKey = null;
  store.calls = [];
  const complete = await publishPlan({ plan, preview, approvedDigest: digest(plan), store });
  assert.equal(complete.result, 'complete');
  assert(store.calls.some(([name, key]) => name === 'ensure-project' && key === 'parent'));
});
