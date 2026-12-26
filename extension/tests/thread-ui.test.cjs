const test = require('node:test');
const assert = require('node:assert/strict');
const { features } = require('../patches/features.cjs');
const { patchPromptRail } = require('../patches/thread-ui.cjs');
const { movedPlaces, patched } = require('./t3-code.cjs');
const { React, runtime, mount } = require('./tiny-react.cjs');

// Runs the code that the patch adds to the chat, with a pane and a message box of a given size.
const files = patched(root => { for (const { id, run } of features) if (!['limits', 'routing', 'enhance'].includes(id)) run(root); }, { rename: name => 't3_' + name });
const added = files.ChatView.split('import {bb as routerEffortLabel} from "./ownerWindow-a.js";')[1];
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
  const code = Function('t3_react', 't3_jsx', 'routerEffortLabel', 't3_icon', 't3_context', 't3_composer', 'RouterTargetContext', 'localStorage', 'ResizeObserver',
    added + '\nreturn { RouterCard, RouterComposer, RouterRunning, RouterThread, useRouterPick };')(
    React, runtime, selection => selection.options?.[0]?.value, 'icon', 'provider', 'message-box', 'context', localStorage, ResizeObserver);
  const shown = [];
  const show = (component, props) => { const view = mount(component, props, () => ({ parentElement })); shown.push(view); return view; };
  return {
    saved, show,
    thread: (changes = {}) => {
      let router = { threadId: 'chat', selection, effort: 'Low', runtime: null, providers, runs: [], agents: [], shells: [], ...changes };
      const view = show(code.RouterThread, { router, workspace: 'native' });
      return { ...view, update: changes => view.update({ router: router = { ...router, ...changes } }) };
    },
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

test('the chat and its prompt list use the patched parts', () => {
  const { ChatView, ReadOnlyThreadTimeline: timeline } = files;
  assert.match(ChatView, /useRouterPick\(t3_composerThread,t3_picked\);let /);
  // The rail is drawn again when T3's list of unloaded turns changes.
  assert.match(timeline, /\(RouterPrompts,\{ref:t3_r4,scrollNode:t3_scroll,items:t3_items,history:t3_history,/);
  assert.match(timeline, /t\[473\]!==t3_history/);
  assert.match(timeline, /t\[473\]=t3_history,/);
  // Row numbers change while T3 loads earlier turns, so a jump follows the prompt's key.
  assert.match(timeline, /t3_list\.current\?\.scrollToKey\(\{key:e\.id,/);
  const moved = patched(root => patchPromptRail(root), { files: movedPlaces }).ReadOnlyThreadTimeline;
  assert.match(moved, /onSelect:jump\(leave,list\)\}\):null/);
  assert.match(moved, /function jump\(e,t\)\{return n=>\{e\(\),t\.current\?\.scrollToKey\(\{key:n\.id,/);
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
