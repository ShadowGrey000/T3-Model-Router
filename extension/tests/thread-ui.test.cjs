const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { patchThreadUI } = require('../patches/thread-ui.cjs');
const { React, runtime, mount } = require('./tiny-react.cjs');

// The places in Nightly's two files that the patch looks for, and nothing else.
const nightly = {
  'ChatView-a.js': ['modelLabel:$d,effortLabel:tf', '(0,$.jsx)(fg,{driverKind:', 'projectedSubagents:vp,', 'childSubagentShells:Op,',
    'runs:Ov,latestRun:ji', 'Mk as rn,', '(0,$.jsx)(E3,{value:Ku,children:(0,$.jsx)(dP,', 'activeThreadId:Sa,', 'className:`group/details-items`,children:[',
    'Jv=Yd?(0,$.jsx)(IM,{', 'activeThreadId:b,activeThread:x,', 'let ja=Aa,Na=Bi,', 'ref:e4(l,n,e.locale),className:`tabular-nums`}),(0,$.jsx)(F9,', 'usage:n.usage?(0,$.jsx)(iI,{...e.usage,'],
  'ReadOnlyThreadTimeline-b.js': ['className:m,children:[h,g]})}),t[14]=m,t[15]=h,t[16]=g,t[17]=_', 'historyControls:Be}=e,',
    't[471]!==N||t[472]!==yi||t[473]!==zi||t[474]!==Dr||', '(0,Z.jsx)(b1,{ref:Vi,scrollNode:oi,items:Dr,hasPersistentGutter:yi,',
    'N.current?.scrollToIndex({index:e.rowIndex,', 't[471]=N,t[472]=yi,t[473]=zi,t[474]=Dr,'],
};
function patched(files = nightly) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 't3-router-ui-'));
  try {
    fs.mkdirSync(path.join(root, 'assets'));
    for (const [name, places] of Object.entries(files)) fs.writeFileSync(path.join(root, 'assets', name), places.join('\n'));
    patchThreadUI(root);
    return Object.keys(files).map(name => fs.readFileSync(path.join(root, 'assets', name), 'utf8'));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

// Runs the code that the patch adds to the chat, with a pane and a message box of a given size.
const added = patched()[0].split('import {RouterTargetContext} from "./ReadOnlyThreadTimeline-b.js";')[1];
function chat({ pane = 1244, side = 254, box = true } = {}) {
  const saved = new Map(), watched = new Map();
  const size = { pane, side };
  const column = { getBoundingClientRect: () => ({ right: 1500 - size.side }) };
  const parentElement = {
    getBoundingClientRect: () => ({ right: 1500, width: size.pane }),
    parentElement: { querySelector: () => box ? column : null },
  };
  const localStorage = { getItem: key => saved.get(key) ?? null, setItem: (key, value) => saved.set(key, value), removeItem: key => saved.delete(key) };
  class ResizeObserver { constructor(run) { this.run = run; } observe(element) { watched.set(element, this.run); } disconnect() { watched.clear(); } }
  const code = Function('Z', '$', 'routerEffortLabel', 'fg', 'E3', 'IM', 'RouterTargetContext', 'localStorage', 'ResizeObserver',
    added + '\nreturn { RouterCard, RouterComposer, RouterRunning, RouterThread, useRouterPick };')(
    React, runtime, selection => selection.options?.[0]?.value, 'icon', 'provider', 'message-box', 'context', localStorage, ResizeObserver);
  const shown = [];
  const show = (component, props) => { const view = mount(component, props, () => ({ parentElement })); shown.push(view); return view; };
  return {
    saved, show,
    thread: (changes = {}) => show(code.RouterThread, { threadId: 'chat', selection, effort: 'Low', runtime: null, providers, runs: [], agents: [], shells: [], ...changes }),
    card: () => show(code.RouterCard, { threadId: 'chat' }),
    details: () => show(code.RouterRunning, { threadId: 'chat' }),
    line: () => show(code.RouterComposer, { activeThreadId: 'chat' }),
    pick: selection => show(props => { code.useRouterPick('chat', props.selection); return null; }, { selection }),
    resize: changes => { Object.assign(size, changes); watched.get('side' in changes ? column : parentElement)?.(); },
  };
}
const choice = (instanceId, model, effort) => ({ instanceId, model, options: effort ? [{ id: 'reasoningEffort', value: effort }] : [] });
const selection = choice('a', 'sol', 'Low');
const providers = [
  { instanceId: 'a', displayName: 'Personal', driver: 'codex', models: [{ slug: 'sol', name: 'GPT Sol' }, { slug: 'luna', name: 'GPT Luna' }] },
  { instanceId: 'b', displayName: 'Work', driver: 'codex', models: [{ slug: 'sol', name: 'GPT Sol' }] },
];
const working = { runtime: { activeRunId: 'run' }, runs: [{ id: 'run', status: 'running', providerInstanceId: 'b', modelSelection: choice('b', 'sol', 'High') }] };
const state = card => card.tree && [card.tree.props['data-room'], card.tree.props['data-open']];
const toggle = card => card.find(node => node.type === 'button')[0].props.onClick();

test('the patch needs every place it changes exactly once', () => {
  const [chatView, timeline] = patched();
  assert.match(chatView, /routerPick=useRouterPick\(b,ja\)/);
  // The rail is drawn again when T3's list of unloaded turns changes.
  assert.match(timeline, /\(RouterPrompts,\{ref:Vi,scrollNode:oi,items:Dr,history:Be,/);
  assert.match(timeline, /t\[472\]!==Be/);
  assert.match(timeline, /t\[472\]=Be,/);
  // Row numbers change while T3 loads earlier turns, so a jump follows the prompt's key.
  assert.match(timeline, /N\.current\?\.scrollToKey\(\{key:e\.id,/);
  for (const [name, places] of Object.entries(nightly)) places.forEach((place, i) => {
    assert.throws(() => patched({ ...nightly, [name]: places.toSpliced(i, 1) }), /Unsupported Nightly/, place);
  });
  assert.throws(() => patched({ ...nightly, 'ChatView-a.js': [...nightly['ChatView-a.js'], 'Mk as rn,'] }), /Unsupported Nightly/);
});

test('the card names the account, model and effort of the running chat', () => {
  const { thread, card, line } = chat();
  const chatThread = thread(), shown = card(), box = line();
  assert.equal(shown.text(), 'Next message Account Personal Model GPT Sol Effort Low');
  assert.equal(box.text(), 'Next Account Personal Model GPT Sol Effort Low');
  chatThread.update(working);
  assert.equal(shown.text(), 'Running now Account Work Model GPT Sol Effort High');
  assert.equal(box.text(), 'Running Account Work Model GPT Sol Effort High');
  assert.equal(shown.find(node => node.type === 'span')[0].props['data-running'], true);
  chatThread.update({ runtime: null, runs: [] });
  assert.match(shown.text(), /^Next message .*Personal/);
  chatThread.unmount();
  assert.equal(shown.tree, null, 'nothing to show without a chat');
});

test('the card is open only with room beside the messages', () => {
  const { thread, card, resize } = chat({ side: 246 });
  thread();
  const shown = card();
  assert.deepEqual(state(shown), [true, true]);
  // T3's chat width setting moves the messages without a change of the pane.
  resize({ side: 245 });
  assert.deepEqual(state(shown), [false, false]);
  assert.equal(shown.text(), 'Next message GPT Sol');
  resize({ side: 400 });
  assert.deepEqual(state(shown), [true, true]);
});

test('without a message box the card reckons with the usual chat width', () => {
  const { thread, card, resize } = chat({ box: false, pane: 1292 });
  thread();
  const shown = card();
  assert.deepEqual(state(shown), [true, true]);
  resize({ pane: 1290 });
  assert.deepEqual(state(shown), [false, false]);
});

test('a folded card stays folded, a card opened for a moment does not stay open', () => {
  const wide = chat();
  wide.thread();
  toggle(wide.card());
  assert.deepEqual([...wide.saved], [['t3-router-card', 'closed']]);
  const later = wide.card();
  assert.deepEqual(state(later), [true, false]);
  toggle(later);
  assert.equal(wide.saved.size, 0);
  assert.deepEqual(state(wide.card()), [true, true]);

  const narrow = chat({ side: 48 });
  narrow.thread();
  const small = narrow.card();
  toggle(small);
  assert.deepEqual(state(small), [false, true]);
  toggle(small);
  assert.deepEqual(state(small), [false, false]);
  assert.equal(narrow.saved.size, 0, 'a narrow window changes nothing for wide ones');
});

test('open Thread Details show the card instead', () => {
  const { thread, card, details } = chat();
  thread(working);
  const shown = card(), panel = details();
  assert.equal(shown.tree, null);
  assert.equal(panel.text(), 'Running now Running Account Work Model GPT Sol Effort High');
  panel.unmount();
  assert.deepEqual(state(shown), [true, true]);
});

test('a new chat shows what its message box has picked', () => {
  const { thread, card, pick } = chat();
  const chatThread = thread({ selection: { instanceId: 't3code_no_provider', model: '' }, effort: null }), shown = card();
  assert.equal(shown.text(), 'Next message Account Unknown Model Unknown Effort Default');
  const box = pick(choice('a', 'luna', 'Medium'));
  assert.equal(shown.text(), 'Next message Account Personal Model GPT Luna Effort Medium');
  box.update({ selection: choice('b', 'sol', 'High') });
  assert.equal(shown.text(), 'Next message Account Work Model GPT Sol Effort High');
  // The next choice never hides what runs now.
  box.update({ selection: choice('a', 'luna', 'Medium') });
  chatThread.update(working);
  assert.equal(shown.text(), 'Running now Account Work Model GPT Sol Effort High');
});
