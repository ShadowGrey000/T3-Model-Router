const assert = require('node:assert/strict');
const { spawn, execFileSync } = require('node:child_process');
const { randomUUID } = require('node:crypto');
const { once } = require('node:events');
const fs = require('node:fs/promises');
const net = require('node:net');
const os = require('node:os');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const test = require('node:test');
const { installStamp } = require('../update.cjs');

const cli = process.env.T3_ROUTER_TEST_CLI;

async function fixture(t) {
  const { makeSubmissionRouter, requestedRouter } = await import('../submission.mjs');
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'router-submission-'));
  const workspace = path.join(root, 'project');
  await fs.mkdir(workspace);
  const repo = path.join(__dirname, '../..');
  const bindings = JSON.parse(await fs.readFile(path.join(repo, 'bindings.example.json'), 'utf8'));
  const original = {
    ...bindings, AutoRoute: true, AutoExecute: 'Automatic', RoutingMode: 'Prompt',
    AiRouting: false, QuotaRerouting: false,
  };
  const save = values => fs.writeFile(path.join(root, 'bindings.local.json'), JSON.stringify({ ...original, ...values }));
  await save({});
  await fs.copyFile(path.join(repo, 'routes.json'), path.join(root, 'routes.json'));
  await fs.copyFile(path.join(__dirname, '../bridge.cjs'), path.join(root, 'bridge.cjs'));
  await fs.copyFile(path.join(__dirname, '../update.cjs'), path.join(root, 'update.cjs'));
  for (const name of ['app.asar', 'server.asar']) await fs.writeFile(path.join(root, name), 'Mock T3 build stamp');

  const listener = net.createServer();
  await new Promise(resolve => listener.listen(0, '127.0.0.1', resolve));
  const { port } = listener.address();
  await new Promise(resolve => listener.close(resolve));
  const token = randomUUID();
  await fs.writeFile(path.join(root, 'bridge.json'), JSON.stringify({
    root, port, token, cli, resources: root, stamp: installStamp(root),
  }));
  const service = spawn(process.execPath, [path.join(root, 'bridge.cjs')], {
    env: { ...process.env, T3CODE_HOME: path.join(root, 'isolated-t3') },
    stdio: 'ignore', windowsHide: true,
  });
  const exit = once(service, 'exit');
  t.after(async () => {
    service.kill();
    await exit;
    await fs.rm(root, { force: true, recursive: true });
  });
  const url = `http://127.0.0.1:${port}/submission`;
  const calls = [];
  async function request(args) {
    calls.push(args);
    const response = await fetch(url, {
      method: 'POST',
      headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' },
      body: JSON.stringify(args),
    });
    const data = await response.json();
    if (!response.ok) throw Error(data.error);
    return data;
  }
  for (let attempt = 0;; attempt += 1) {
    try { await request({ action: 'enabled' }); break; }
    catch (error) {
      if (attempt === 99 || service.exitCode !== null) throw error;
      await delay(25);
    }
  }
  calls.length = 0;
  const messages = [];
  const prompts = [];
  const scopes = new Map();
  const reports = [];
  const classifications = [];
  let answer = () => ({ status: 'completed' });
  let confirm = true;
  let structuredThinkingOutput = true;
  let thinkingGoal = 'Fix the parser';
  const environment = 'isolated-t3';
  const report = status => reports.push(status);
  const makeRouter = () => makeSubmissionRouter({
    request, report, uuid: randomUUID, delay: () => delay(10), now: () => Date.now(),
    promptUser: async (...args) => { prompts.push(args); return confirm; },
  });
  const prepare = makeRouter();
  const state = id => {
    if (!scopes.has(id)) scopes.set(id, {
      thread: { runtimeMode: 'approval-required', interactionMode: 'default' },
      runs: [], messages: [], turnItems: [],
    });
    return scopes.get(id);
  };
  const selection = target => ({
    instanceId: target.providerInstanceId, model: target.model,
    options: Object.entries(target.options).map(([id, value]) => ({ id, value })),
  });
  const send = async command => {
    const input = command.input;
    messages.push(command);
    const proj = state(input.threadId);
    const id = 'run:' + input.message.messageId;
    const result = answer(command, messages.length);
    proj.runs.push({
      id, userMessageId: input.message.messageId, modelSelection: input.modelSelection,
      providerInstanceId: input.modelSelection.instanceId, status: result.status,
    });
    proj.thread.modelSelection = input.modelSelection;
    if (result.failure) proj.turnItems.push({ type: 'error', runId: id, failure: result.failure });
    else proj.messages.push({ role: 'assistant', runId: id, text: result.text ?? 'Mock T3 reply' });
    return { _tag: 'Success' };
  };
  const native = {
    read: async id => structuredClone(state(id)),
    interrupt: async () => {},
    classify: async ({ text, thread, message, selection, schema }) => {
      classifications.push({ thread, message, selection });
      const { choice } = JSON.parse(text.slice(text.indexOf('\n') + 1));
      assert.doesNotMatch(JSON.stringify(schema), /"pattern":/, "T3 disables schema patterns");
      assert.ok(schema.properties.tasks.items.required.includes('goal'));
      if (choice.routingMode !== 'Prompt' && !choice.fixedSteps.length) {
        assert.equal(schema.properties.tasks.items.properties.goal.minLength, 1);
      }
      const account = choice.accounts[0];
      const model = Object.keys(account.models)[0];
      const decision = {
        revision: choice.revision,
        tasks: [{
          kind: 'Change', profile: 'Build', ...(thinkingGoal === undefined ? {} : { goal: thinkingGoal }),
          account: account.account, model, effort: account.models[model][0], reason: 'One source change',
        }],
      };
      state(thread).runs.push({
        id: 'classification', userMessageId: message, providerInstanceId: selection.instanceId,
        modelSelection: selection, status: 'completed',
        ...(structuredThinkingOutput ? { output: { value: decision } } : {}),
      });
      if (!structuredThinkingOutput) state(thread).messages.push({
        role: 'assistant', runId: 'classification', text: JSON.stringify(decision),
      });
    },
  };
  const input = (values = {}) => ({
    id: randomUUID(), thread: randomUUID(), workspace, environment, project: 'mock-project', native,
    prompt: 'Investigate this project and fix the bugs', explicit: false, existing: false, attachments: false,
    sender: { instanceId: 'codex', model: 'gpt-6.2-sol', options: [] },
    selection, ...values,
  });
  const command = (i, route, extra = {}) => ({
    environmentId: environment,
    input: {
      threadId: i.thread, modelSelection: route.selection, runtimeMode: 'approval-required', interactionMode: 'default',
      message: { role: 'user', messageId: i.id, text: route.text ?? i.prompt, attachments: [] },
      ...extra,
    },
  });
  const status = i => request({
    action: 'status', id: i.id, thread: i.thread, workspace, environment,
  });
  async function until(fn) {
    for (let attempt = 0; attempt < 300; attempt += 1) {
      const result = await fn();
      if (result) return result;
      await delay(10);
    }
    assert.fail('Timed out waiting for the test receipt');
  }
  async function finish(i, route, extra) {
    assert.ok(route);
    await route.send(send, command(i, route, extra));
    await route.dispose();
    await until(() => reports.some(e => e.thread === i.thread && e.text === 'Router completed'));
    assert.equal((await status(i)).phase, 'closed');
  }
  return {
    root, workspace, request, calls, messages, scopes, reports, prompts, classifications, input,
    status, save, command, send, prepare, finish, until, makeRouter, requestedRouter,
    setAnswer: next => { answer = next; }, setConfirm: next => { confirm = next; },
    useThinkingMessage: () => { structuredThinkingOutput = false; },
    setThinkingGoal: value => { thinkingGoal = value; },
  };
}

test('ordinary OFF, explicit OFF and settings read again on the next prompt', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ AutoRoute: false });
  assert.equal(await f.prepare(f.input()), null);
  assert.deepEqual(f.calls.map(call => call.action), ['enabled']);
  const explicit = f.input({ prompt: '/route Fix the parser', explicit: f.requestedRouter('/route Fix the parser') });
  const planned = await f.prepare(explicit);
  assert.equal(planned.text, 'Fix the parser');
  await f.finish(explicit, planned);
  assert.equal((await f.request({ action: 'enabled' })).enabled, false);
  await f.save({ AutoRoute: true });
  const ordinary = f.input();
  await f.finish(ordinary, await f.prepare(ordinary));
  assert.equal(f.messages.length, 2);
});

test('native bootstrap and follow-up retain attachments, references, settings and receipts', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ KeepHistory: false, ModelRouting: false });
  const i = f.input({ attachments: true, catalog: () => ({ codex: ['gpt-6.2-sol'] }) });
  const route = await f.prepare(i);
  const payload = {
    message: { role: 'user', messageId: i.id, text: i.prompt,
      attachments: [{ id: 'image-1' }], context: { records: [{ contextId: 'file-mention' }] } },
    bootstrap: { createThread: { projectId: i.project, worktreePath: 'mock-worktree' } },
  };
  await f.finish(i, route, payload);
  const first = f.messages[0].input;
  assert.equal(first.message, payload.message);
  assert.equal(first.bootstrap, payload.bootstrap);
  assert.equal(first.commandId, i.id);
  assert.equal(first.runtimeMode, 'approval-required');
  assert.equal(first.modelSelection.model, 'gpt-6.2-sol');
  const followup = f.input({ thread: i.thread, existing: true, prompt: 'Keep the earlier behavior' });
  const priorReports = f.reports.length;
  const next = await f.prepare(followup);
  await next.send(f.send, f.command(followup, next));
  await f.until(() => f.reports.slice(priorReports).some(e => e.text === 'Router completed'));
  assert.equal(f.messages[1].input.threadId, i.thread);
  assert.equal(f.messages[1].input.message.text, followup.prompt);
  assert.equal((await f.status(followup)).phase, 'closed');
  const v2RetiredDir = path.join(f.root, 'missions', 'activity', 'v2', 'retired');
  const v2HistDir = path.join(f.root, 'missions', 'activity', 'v2', 'history');
  const readRecords = async dir => {
    try {
      const names = (await fs.readdir(dir)).filter(n => n.endsWith('.json'));
      return Promise.all(names.map(async n => JSON.parse(await fs.readFile(path.join(dir, n), 'utf8'))));
    } catch { return []; }
  };
  assert.equal((await readRecords(v2HistDir)).length, 0);
  const records = (await readRecords(v2RetiredDir))
    .filter(r => r.scope?.thread_id === i.thread);
  assert.ok(records.length >= 2, 'expected both requests tracked independently in v2 activity store');
  const latest = records.sort((a, b) => Date.parse(a.updated_at ?? 0) - Date.parse(b.updated_at ?? 0)).at(-1);
  assert.equal(latest.status, 'Completed');
  assert.equal(latest.prompt ?? null, null);
  const files = await fs.readdir(path.join(f.root, 'missions'));
  assert.ok(!files.includes('history.local.json') && !files.includes('requests.local.json'));
});

test('ConfirmFirst and cancellation gate the native command', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ AutoExecute: 'ConfirmFirst' });
  const i = f.input();
  f.setConfirm(false);
  await assert.rejects(f.prepare(i), /canceled/i);
  assert.equal(f.messages.length, 0);
  assert.equal((await f.status(i)).phase, 'closed');
  f.setConfirm(true);
  const next = f.input();
  await f.finish(next, await f.prepare(next));
  assert.match(f.prompts[1][1], /codex.*gpt-/i);
  assert.equal(f.messages.length, 1);
});

test('confirmed quota failure moves a Prompt turn across providers in the original thread', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({
    AccountOrder: ['personal', 'backup_antigravity'], AllowProviderChange: true, Fallback: 'Automatic',
  });
  f.setAnswer((_, index) => index === 1
    ? { status: 'failed', failure: { class: 'usage_limit', message: 'Test fixture exhausted' } }
    : { status: 'completed' });
  const i = f.input();
  await f.finish(i, await f.prepare(i));
  assert.equal(f.messages.length, 2);
  assert.deepEqual(f.messages.map(c => c.input.modelSelection.instanceId), ['codex', 'antigravity']);
  assert.ok(f.messages.every(c => c.input.threadId === i.thread));
  assert.notEqual(f.messages[0].input.commandId, f.messages[1].input.commandId);
  assert.match(f.messages[1].input.message.text, /confirmed provider usage limit/);
});

test('routing AI runs once before an Auto turn; file-specific exclusions remain scoped', { skip: !cli }, async t => {
  const f = await fixture(t);
  f.useThinkingMessage();
  await f.save({ RoutingMode: 'Auto', AiRouting: true, AccountRouting: 'Ai', ModelPreset: 'Auto', EffortPreset: 'Auto' });
  const i = f.input({ prompt: 'Fix the parser. Do not change routes.json.' });
  await f.finish(i, await f.prepare(i));
  assert.equal(f.classifications.length, 1);
  assert.notEqual(f.classifications[0].thread, i.thread);
  assert.equal(f.calls.find(call => call.action === 'thinking').thinkingThread, f.classifications[0].thread);
  assert.equal(f.calls.filter(call => call.action === 'start').length, 1);
  assert.equal(f.calls.filter(call => call.action === 'decision').length, 1);
  assert.equal(f.messages[0].input.message.text, i.prompt);
});

test('missing and blank AI goals never dispatch the user request', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ RoutingMode: 'Auto', AiRouting: true });
  for (const goal of [undefined, '', '   ']) {
    f.setThinkingGoal(goal);
    const input = f.input({ prompt: 'Build an interactive visual map.' });
    await assert.rejects(f.prepare(input), /Missing or invalid AI goal/);
    assert.equal(f.messages.length, 0);
    assert.equal(input.prompt, 'Build an interactive visual map.');
    assert.equal((await f.status(input)).phase, 'closed');
  }
  assert.equal(f.calls.some(call => call.action === 'arm'), false);
});

test('the MCP guard recognizes routed and thinking threads even if the request was rephrased', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ RoutingMode: 'Auto', AiRouting: true });
  const mcp = path.join(path.dirname(cli), process.platform === 'win32' ? 'RouterMcp.exe' : 'RouterMcp');
  const input = JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: {
    name: 'router_plan', arguments: { mission: 'A rephrased request', workspace: f.workspace },
  } }) + '\n';
  const invoke = thread => JSON.parse(execFileSync(mcp, ['--root', f.root], {
    input, encoding: 'utf8', windowsHide: true,
    env: { ...process.env, T3CODE_HOME: path.join(f.root, 'isolated-t3'), T3CODE_THREAD_ID: thread },
  })).result;
  const original = f.input();
  const route = await f.prepare(original);
  for (const thread of [original.thread, f.classifications[0].thread]) {
    assert.equal(invoke(thread).isError, true);
    assert.match(invoke(thread).content[0].text, /already routed/);
  }
  assert.notEqual(invoke('other-t3-thread').isError, true);
  await route.dispose();
});

test('a permission change during preflight leaves the request unsent', { skip: !cli }, async t => {
  const f = await fixture(t);
  const first = f.input();
  await f.finish(first, await f.prepare(first));
  const next = f.input({ thread: first.thread, existing: true });
  const route = await f.prepare(next);
  f.scopes.get(first.thread).thread.runtimeMode = 'full-access';
  await assert.rejects(route.send(f.send, f.command(next, route)), /permissions changed/);
  await route.dispose();
  assert.equal(f.messages.length, 1);
  assert.equal((await f.status(next)).phase, 'closed');
});

test('ordered Mission emits two distinct commands in the same conversation', { skip: !cli }, async t => {
  const f = await fixture(t);
  const routes = JSON.parse(await fs.readFile(path.join(f.root, 'routes.json'), 'utf8'));
  await f.save({
    RoutingMode: 'Mission', ActiveMissionProfile: 'Inspect then verify',
    MissionProfiles: {
      'Inspect then verify': {
        routes, steps: [
          { Kind: 'Inspect', Profile: 'Survey', Goal: 'Inspect the parser' },
          { Kind: 'Verify', Profile: 'Check', Goal: 'Verify parser behavior' },
        ],
      },
    },
  });
  const i = f.input();
  await f.finish(i, await f.prepare(i));
  assert.equal(f.messages.length, 2);
  assert.match(f.messages[0].input.message.text, /Goal: Inspect the parser/);
  assert.match(f.messages[1].input.message.text, /Goal: Verify parser behavior/);
  assert.equal(f.messages[1].input.threadId, i.thread);
});

test('a failed check is fixed by a stronger model after approval, and the result can be rated', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ RoutingMode: 'Auto', AutoExecute: 'ConfirmFirst', EscalateOnFailure: true });
  f.setAnswer((_, index) => ({ status: 'completed', text: index === 2 ? 'The form loses its data.\n\nRouter step status: failed' : 'Done' }));
  const i = f.input({ prompt: 'Fix the button, then test the form, then fix the header' });
  await f.finish(i, await f.prepare(i));
  const texts = f.messages.map(c => c.input.message.text);
  assert.equal(texts.length, 5);
  assert.match(texts[1], /Router step status: failed$/);
  assert.doesNotMatch(texts[0] + texts[2], /status: failed/);
  assert.match(texts[2], /Kind: Change\nGoal: Fix the problems that step 2 found/);
  assert.doesNotMatch(texts[2], /usage limit/);
  assert.match(texts[3], /Kind: Verify/);
  // The later step keeps the target the user approved, so nothing else is asked.
  assert.match(texts[4], /header/);
  assert.deepEqual(f.prompts.map(p => p[0]), ['Approve router plan?', 'Fix with a stronger model?']);

  const { rate } = f.reports.at(-1);
  await rate(false);
  const { runs } = JSON.parse(await fs.readFile(path.join(f.root, 'outcomes.local.json'), 'utf8'));
  assert.deepEqual(runs.map(run => run.good), [false, false, false, false, false]);
  assert.equal(runs[0].end, 'Failed');
});

test('declining the stronger model ends the request', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ RoutingMode: 'Auto', AutoExecute: 'ConfirmFirst', EscalateOnFailure: true });
  f.setAnswer((_, index) => {
    if (index === 2) f.setConfirm(false);
    return { status: 'completed', text: index === 2 ? 'Router step status: failed' : 'Done' };
  });
  const i = f.input({ prompt: 'Fix the button, then test the form' });
  const route = await f.prepare(i);
  await route.send(f.send, f.command(i, route));
  await f.until(() => f.calls.some(call => call.action === 'cancel'));
  // The router answers one call at a time for each project.
  await f.until(async () => (await f.status(i).catch(() => ({}))).phase === 'closed');
  assert.equal(f.messages.length, 2);
  assert.equal(f.reports.at(-1).text, 'Router canceled');
});

test('incompatible attachments leave the native draft untouched', { skip: !cli }, async t => {
  const f = await fixture(t);
  const i = f.input({ attachments: true, selection: () => null });
  await assert.rejects(f.prepare(i), /cannot preserve this conversation and its attachments/);
  assert.equal(f.messages.length, 0);
  assert.equal((await f.status(i)).phase, 'closed');
});

test('same-project conversations plan independently and a replay cannot arm twice', { skip: !cli }, async t => {
  const f = await fixture(t);
  const a = f.input();
  const b = f.input();
  const [first, second] = await Promise.all([f.prepare(a), f.prepare(b)]);
  await assert.rejects(f.prepare(a), /already has a routed request/);
  await Promise.all([f.finish(a, first), f.finish(b, second)]);
  const call = (action, i, fields) => f.request({ action, id: i.id, thread: i.thread,
    workspace: i.workspace, environment: i.environment, ...fields });
  await assert.rejects(call('start', a, { prompt: a.prompt }), /already routed/);
  await assert.rejects(call('arm', b, { message: b.id }), /already issued or canceled/);
});

test('restart reconciles a receipt without sending a second command', { skip: !cli }, async t => {
  const f = await fixture(t);
  const a = f.input();
  const call = (action, fields) => f.request({ action, id: a.id, thread: a.thread,
    workspace: a.workspace, environment: a.environment, ...fields });
  await call('start', { prompt: a.prompt });
  const dispatch = await call('next', { message: a.id });
  await call('arm', { message: a.id });
  await f.send(f.command(a, { selection: a.selection(dispatch.delegateTarget) }));
  const next = f.input({ thread: a.thread });
  const route = await f.makeRouter()(next);
  assert.equal((await f.status(a)).phase, 'closed');
  assert.equal(f.messages.length, 1);
  await f.finish(next, route);
  assert.equal(f.messages.length, 2);
  assert.equal(f.prompts.length, 0);
});

test('requests that a reload left unsent do not block the chat', { skip: !cli }, async t => {
  const f = await fixture(t);
  const next = f.input();
  const left = [f.input({ thread: next.thread }), f.input({ thread: next.thread })];
  const call = (action, i, fields) => f.request({ action, id: i.id, thread: i.thread,
    workspace: i.workspace, environment: i.environment, ...fields });
  await call('start', left[0], { prompt: left[0].prompt });
  await call('start', left[1], { prompt: left[1].prompt, independent: true });
  await call('next', left[1], { message: left[1].id });
  await f.finish(next, await f.makeRouter()(next));
  for (const i of left) assert.equal((await f.status(i)).phase, 'closed');
  assert.equal(f.messages.length, 1);
  assert.equal(f.prompts.length, 0);
});

test('an interrupted planning turn is stopped and archived by the next message', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ RoutingMode: 'Auto', AiRouting: true });
  const old = f.input();
  const call = (action, fields) => f.request({ action, id: old.id, thread: old.thread,
    workspace: old.workspace, environment: old.environment, ...fields });
  assert.ok((await call('start', { prompt: old.prompt })).choice);
  await call('thinking', { thinkingThread: 'lost-planning' });
  const next = f.input({ thread: old.thread });
  const stopped = [];
  const archived = [];
  next.native = { ...next.native, interrupt: async id => { stopped.push(id); }, archive: async id => { archived.push(id); } };
  await f.finish(next, await f.makeRouter()(next));
  assert.deepEqual(stopped, ['lost-planning']);
  assert.deepEqual(archived, ['lost-planning', f.classifications[0].thread]);
});

test('a sent message that T3 does not show needs a decision, which then sends', { skip: !cli }, async t => {
  const f = await fixture(t);
  const a = f.input();
  const call = (action, fields) => f.request({ action, id: a.id, thread: a.thread,
    workspace: a.workspace, environment: a.environment, ...fields });
  await call('start', { prompt: a.prompt });
  await call('next', { message: a.id });
  await call('arm', { message: a.id });
  f.setConfirm(false);
  await assert.rejects(f.makeRouter()(f.input({ thread: a.thread })), /canceled/);
  assert.equal((await f.status(a)).phase, 'issued');
  f.setConfirm(true);
  const next = f.input({ thread: a.thread });
  await f.finish(next, await f.makeRouter()(next));
  assert.equal((await f.status(a)).phase, 'closed');
  assert.equal(f.messages.length, 1);
});

test('the switch of one chat overrides the default', { skip: !cli }, async t => {
  const f = await fixture(t);
  assert.equal(await f.prepare(f.input({ enabled: false })), null);
  assert.equal(f.calls.length, 0);
  await f.save({ AutoRoute: false });
  assert.equal(await f.prepare(f.input()), null);
  const on = f.input({ enabled: true });
  await f.finish(on, await f.prepare(on));
  assert.equal(f.messages.length, 1);
});

test('failed planning can send the message without the router', { skip: !cli }, async t => {
  const f = await fixture(t);
  await f.save({ RoutingMode: 'Auto', AiRouting: true });
  f.setThinkingGoal('');
  f.setConfirm('native');
  const i = f.input();
  assert.equal(await f.prepare(i), null);
  assert.match(f.prompts[0][1], /Missing or invalid AI goal/);
  assert.equal((await f.status(i)).phase, 'closed');
  // A command stays unsent.
  const explicit = f.input({ prompt: '/route Fix the parser', explicit: true });
  await assert.rejects(f.prepare(explicit), /Missing or invalid AI goal/);
  assert.equal(f.messages.length, 0);
});

test('missing bridge or incompatible model cannot fall through to native send', async () => {
  const { makeSubmissionRouter } = await import('../submission.mjs');
  const router = makeSubmissionRouter({
    request: async () => { throw Error('Bridge unavailable'); }, report() {},
  });
  await assert.rejects(router({ id: 'a', environment: 'local', thread: 'chat' }), /Bridge unavailable/);
});

// A router whose gateway answers from a script, for cases that need every account to be limited.
async function scripted(next, delay = async () => {}) {
  const { makeSubmissionRouter } = await import('../submission.mjs');
  const target = { providerInstanceId: 'codex', model: 'gpt-6.2-sol', options: {} };
  const calls = [];
  const reports = [];
  const projection = { thread: { runtimeMode: 'full-access', interactionMode: 'default' }, runs: [], messages: [], turnItems: [] };
  const wait = { action: 'wait_and_retry', finished: false, retryAfterSeconds: 25 };
  const ready = { delegateTarget: target, step: 1, totalSteps: 1, routingMode: 'Prompt', prompt: 'Fix it' };
  const replies = {
    enabled: () => ({ enabled: true }),
    start: () => ({ plan: { tasks: [] } }),
    next: () => next(calls.filter(c => c.action === 'next').length) === 'wait' ? wait : ready,
    receipt: ({ status }) => status === 'failed' ? { phase: 'ready', result: wait } : { phase: 'closed', result: { action: 'mission_complete' } },
  };
  let sent = 0;
  const prepare = makeSubmissionRouter({
    request: async args => { calls.push(args); return replies[args.action]?.(args) ?? {}; },
    report: detail => reports.push(detail), promptUser: async () => true,
    uuid: randomUUID, now: () => Date.now(), delay,
  });
  const input = {
    id: 'message-1', thread: 'thread', environment: 'env', workspace: 'project', project: 'project',
    prompt: 'Fix it', existing: true, attachments: false,
    sender: { instanceId: 'codex', model: 'gpt-6.2-sol' },
    selection: () => ({ instanceId: 'codex', model: 'gpt-6.2-sol', options: [] }),
    native: { read: async () => structuredClone(projection), interrupt: async () => {} },
  };
  const send = async ({ input: { message, modelSelection } }) => {
    const limited = ++sent === 1 && calls.limited;
    const id = 'run-' + sent;
    projection.runs.push({ id, userMessageId: message.messageId, modelSelection,
      providerInstanceId: 'codex', status: limited ? 'failed' : 'completed' });
  };
  const command = route => ({ environmentId: 'env', input: {
    threadId: 'thread', modelSelection: route.selection, runtimeMode: 'full-access', interactionMode: 'default',
    message: { role: 'user', messageId: 'message-1', text: 'Fix it', attachments: [] },
  } });
  const settled = async text => {
    for (let i = 0; i < 200 && !reports.some(r => r.text === text); i += 1) await new Promise(r => setTimeout(r, 5));
    assert.ok(reports.some(r => r.text === text), reports.map(r => r.text).join('\n'));
  };
  return { prepare, input, calls, reports, projection, send, command, settled, count: () => sent };
}

test('a request waits while every account is limited, then sends once', async () => {
  const waits = [];
  const f = await scripted(call => call < 3 ? 'wait' : 'ready', async ms => { waits.push(ms); });
  const route = await f.prepare(f.input);
  assert.deepEqual(waits, [25000, 25000]);
  assert.match(f.reports.find(r => /limited/.test(r.text)).text, /checking again in 25s/);
  await route.send(f.send, f.command(route));
  await f.settled('Router completed');
  assert.equal(f.count(), 1);
});

test('canceling a running step stops it and sends no further step', async () => {
  // The user can cancel before or after T3 shows the run.
  for (const early of [true, false]) {
    const f = await scripted(() => 'ready', ms => new Promise(r => setTimeout(r, Math.min(ms, 5))));
    const interrupted = [];
    f.input.native.interrupt = async id => {
      interrupted.push(id);
      f.projection.runs.at(-1).status = 'interrupted';
    };
    const route = await f.prepare(f.input);
    const send = async command => { await f.send(command); f.projection.runs.at(-1).status = early ? 'queued' : 'running'; };
    await route.send(send, f.command(route));
    if (!early) await f.settled('Executing on codex · gpt-6.2-sol');
    f.reports.at(-1).cancel();
    f.projection.runs.at(-1).status = 'running';
    await f.settled('Router canceled');
    assert.deepEqual([...new Set(interrupted)], ['thread']);
    assert.equal(f.calls.find(c => c.action === 'receipt').status, 'interrupted');
    assert.equal(f.count(), 1);
  }
});

test('slow planning ends after 3 minutes and its chat is stopped and archived', async () => {
  const { makeSubmissionRouter } = await import('../submission.mjs');
  let time = 0;
  const actions = [];
  const target = { providerInstanceId: 'slow', model: 'slow-model', options: {} };
  const prompts = [];
  const prepare = makeSubmissionRouter({
    request: async ({ action }) => ({ enabled: true, ...action === 'start' && { choice: {}, thinking: [{ delegateTarget: target }] } }),
    report() {}, uuid: () => 'planning', now: () => time, delay: async ms => { time += ms; },
    promptUser: async (...args) => { prompts.push(args); return 'native'; },
  });
  const result = await prepare({
    id: 'm', thread: 't', environment: 'e', workspace: 'w', prompt: 'Fix it', existing: false,
    sender: { instanceId: 'slow', model: 'slow-model' }, selection: () => ({ instanceId: 'slow', model: 'slow-model' }),
    native: {
      classify: async () => {}, read: async () => ({ runs: [{ id: 'r', userMessageId: 'planning', status: 'running' }] }),
      interrupt: async id => { actions.push('interrupt ' + id); }, archive: async id => { actions.push('archive ' + id); },
    },
  });
  assert.equal(result, null);
  assert.match(prompts[0][1], /longer than 3 minutes/);
  assert.ok(time < 4 * 60 * 1000);
  assert.deepEqual(actions, ['interrupt planning', 'archive planning']);
});

test('canceling stops the wait at once and sends nothing', async () => {
  const f = await scripted(() => 'wait', () => new Promise(() => {}));
  const pending = assert.rejects(f.prepare(f.input), /canceled/);
  await f.settled('All accounts are limited · checking again in 25s');
  f.reports.at(-1).cancel();
  await pending;
  assert.equal(f.calls.at(-1).action, 'cancel');
  assert.equal(f.count(), 0);
});

test('a limited run continues after the wait, unless the chat moved on', async () => {
  for (const moved of [false, true]) {
    const f = await scripted(call => call === 2 ? 'wait' : 'ready', async ms => {
      // Someone sends their own message during the second wait.
      if (moved && ms === 25000 && f.calls.filter(c => c.action === 'next').length === 2) {
        f.projection.runs.push({ id: 'other', userMessageId: 'other', status: 'completed' });
      }
    });
    f.calls.limited = true;
    const route = await f.prepare(f.input);
    await route.send(f.send, f.command(route));
    await f.settled(moved ? 'The conversation advanced or permissions changed. Review it before continuing.' : 'Router completed');
    assert.equal(f.count(), moved ? 1 : 2);
  }
});
