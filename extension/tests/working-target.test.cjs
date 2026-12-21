const test = require('node:test');
const assert = require('node:assert/strict');
const target = require('../patches/working-target.cjs');

const choice = (instanceId, model, value, id = 'reasoningEffort') =>
  ({ instanceId, model, options: value ? [{ id, value }] : [] });
const providers = [
  { instanceId: 'a', displayName: 'Personal', driver: 'codex' },
  { instanceId: 'b', displayName: 'Work', driver: 'codex' },
  { instanceId: 'c', displayName: 'Third', driver: 'antigravity' },
];
const parent = {
  runtime: { activeRunId: 'run', providerInstanceId: 'a' },
  selection: choice('a', 'base', 'low'), effort: 'Low', providers,
  runs: [], agents: [], shells: [],
};
const child = {
  id: 'step', childThreadId: 'thread', status: 'running',
  modelSelection: choice('b', 'build', 'high'), startedAt: { epochMilliseconds: 10 },
};
const read = changes => target({ ...parent, ...changes }, selection => selection.options?.[0]?.value);

test('active run wins over the composer and a later queued run', () => {
  const runs = [
    { id: 'run', status: 'running', providerInstanceId: 'b', modelSelection: choice('b', 'build', 'medium') },
    { id: 'next', status: 'queued', modelSelection: choice('a', 'future', 'high') },
  ];
  assert.equal(read({ runs }).label, 'build · medium · Work');
});

test('a runtime that still names the previous account never lends its model', () => {
  const runs = [{ id: 'run', status: 'running', providerInstanceId: 'b', modelSelection: choice('b', 'build', 'medium') }];
  const runtime = { activeRunId: 'run', providerInstanceId: 'a', model: 'base' };
  assert.equal(read({ runs, runtime }).label, 'build · medium · Work');
  assert.equal(read({ runs, runtime: { ...runtime, providerInstanceId: 'b', model: 'resolved' } }).label, 'resolved · Work');
});

test('delegated account, model, effort and provider rotate independently while parent is idle', () => {
  const readShell = modelSelection => read({
    runtime: { status: 'idle' }, agents: [child],
    shells: [{ id: 'thread', status: 'running', modelSelection }],
  });
  assert.equal(read({ agents: [child] }).label, 'build · high · Work');
  assert.equal(readShell(choice('a', 'build', 'high')).label, 'build · high · Personal');
  assert.equal(readShell(choice('a', 'review', 'high')).label, 'review · high · Personal');
  assert.equal(readShell(choice('a', 'review', 'low')).label, 'review · low · Personal');
  const next = readShell(choice('c', 'other', 'medium', 'thought_level'));
  assert.equal(next.label, 'other · medium · Third');
  assert.equal(next.provider.driver, 'antigravity');
  assert.equal(next.taskId, 'step');
});

test('missing metadata never borrows the parent or previous model effort', () => {
  const compact = { id: 'thread', status: 'running', modelSelection: choice('b', 'build') };
  assert.equal(read({ agents: [child], shells: [compact] }).label, 'build · high · Work');
  assert.equal(read({ agents: [{ ...child, executedModel: 'actual' }] }).label, 'actual · Work');
  assert.equal(read({ agents: [{ ...child, modelSelection: choice('a', 'base') }] }).label, 'base · Personal');
  assert.equal(read({ agents: [child], providers: [] }).label, 'build · high · b');
});

test('terminal, parked and unrelated children cannot replace this thread', () => {
  for (const status of ['completed', 'failed', 'cancelled', 'interrupted']) {
    assert.equal(read({ agents: [{ ...child, status }] }).taskId, undefined);
    assert.equal(read({ agents: [child], shells: [{ id: 'thread', status }] }).taskId, undefined);
  }
  assert.equal(read({ agents: [{ ...child, parked: true }] }).taskId, undefined);
  assert.equal(read({ shells: [{ id: 'unrelated', status: 'running', modelSelection: child.modelSelection }] }).label,
    'base · low · Personal');
});

test('newest running assignment wins, then returns to the remaining task or parent', () => {
  const next = { ...child, id: 'next', childThreadId: 'other', startedAt: { epochMilliseconds: 20 } };
  assert.equal(read({ agents: [next, child] }).taskId, 'next');
  assert.equal(read({ agents: [child, { ...next, status: 'pending' }] }).taskId, 'step');
  assert.equal(read({ agents: [child, { ...next, status: 'completed' }] }).taskId, 'step');
  assert.equal(read({ agents: [] }).label, 'base · low · Personal');
});

test('a run without an effort shows the default of its model, only in the panel', () => {
  const descriptor = { id: 'effort', options: [{ id: 'low', label: 'Low' }, { id: 'medium', label: 'Medium', isDefault: true }] };
  const providers = [{ instanceId: 'b', displayName: 'Work', models: [{ slug: 'build', capabilities: { optionDescriptors: [descriptor] } }] }];
  const runs = [{ id: 'run', status: 'running', providerInstanceId: 'b', modelSelection: choice('b', 'build') }];
  const current = read({ runs, providers });
  assert.equal(current.effort, 'Medium');
  assert.equal(current.label, 'build · Work');
});

test('the panel fields name the running target and clear when nothing runs', () => {
  const runs = [{ id: 'run', status: 'running', providerInstanceId: 'b', modelSelection: choice('b', 'build', 'medium') }];
  const { account, model, effort, running } = read({ runs });
  assert.deepEqual({ account, model, effort, running }, { account: 'Work', model: 'build', effort: 'medium', running: true });
  assert.equal(read({ agents: [child] }).running, true);
  assert.equal(read({ runtime: { status: 'idle' } }).running, false);
});

test('T3\'s name for no account is never shown as an account', () => {
  const none = read({ runtime: null, selection: { instanceId: 't3code_no_provider', model: '' }, effort: null });
  assert.deepEqual([none.account, none.model, none.effort, none.label], ['', '', '', '']);
  assert.equal(read({ runtime: null, selection: choice('gone', 'base') }).account, 'gone', 'a removed account keeps its name');
});
