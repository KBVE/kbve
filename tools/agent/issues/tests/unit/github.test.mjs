import assert from 'node:assert/strict';
import test from 'node:test';
import { GhIssueStore } from '../../lib/github.mjs';

test('GitHub adapter targets KBVE/kbve explicitly and passes bodies over stdin', async () => {
  const calls = [];
  const run = (args, options = {}) => {
    calls.push({ args, options });
    if (args[0] === 'auth') return '{"hosts":{"github.com":[{"active":true,"state":"success","scopes":"repo, project"}]}}';
    if (args[0] === 'label') return '[{"name":"todo"}]';
    if (args[0] === 'project' && args[1] === 'view') return '{}';
    if (args[0] === 'issue') return 'https://github.com/KBVE/kbve/issues/42';
    if (args[0] === 'api' && args.at(-1).endsWith('/issues/42')) return '{"id":1042}';
    if (args[0] === 'project') return '{}';
    return '{}';
  };
  const store = new GhIssueStore({ run });
  await store.preflight({ labels: ['todo'] });
  await store.create({ title: 'Literal $(unsafe)', body: 'body `literal`' }, { labels: ['todo'], assignees: [] });
  const create = calls.find(({ args }) => args[0] === 'issue');
  assert(create.args.includes('KBVE/kbve'));
  assert(create.args.includes('Literal $(unsafe)'));
  assert.equal(create.options.input, 'body `literal`');
  assert(!create.args.join(' ').includes('body `literal`'));
});

test('preflight rejects missing project write scope before repository calls', async () => {
  const calls = [];
  const run = (args) => {
    calls.push(args);
    return '{"hosts":{"github.com":[{"active":true,"state":"success","scopes":"repo, read:project"}]}}';
  };
  const store = new GhIssueStore({ run });
  await assert.rejects(store.preflight({ labels: ['todo'] }), (error) => error.exitCode === 2 && /project scope/.test(error.message));
  assert.deepEqual(calls.map((args) => args[0]), ['auth']);
});

test('identity search filters exact marker pairs', async () => {
  const run = () => JSON.stringify({ items: [
    { id: 1, number: 2, html_url: 'url', title: 'match', state: 'open', body: '<!-- kbve-agent\nplan: plan-one\nkey: child\n-->' },
    { id: 2, number: 3, html_url: 'url2', title: 'noise', state: 'open', body: 'plan: plan-one elsewhere' },
  ] });
  const store = new GhIssueStore({ project: null, run });
  const found = await store.findByIdentity('plan-one', 'child');
  assert.deepEqual(found.map((issue) => issue.number), [2]);
});

test('issue inspection explicitly targets KBVE/kbve', async () => {
  let called;
  const store = new GhIssueStore({ project: null, run: (args) => {
    called = args;
    return '{"number":123}';
  } });
  await store.getIssue(123);
  assert.deepEqual(called.slice(0, 6), ['issue', 'view', '123', '--repo', 'KBVE/kbve', '--json']);
});
