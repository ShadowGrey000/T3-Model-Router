const test = require('node:test');
const assert = require('node:assert/strict');
const AllCodexUsage = require('../patches/sidebar-usage.cjs');
const { patchUsageBars } = require('../patches/thread-ui.cjs');
const { patched } = require('./t3-code.cjs');
const { React, runtime, mount, text } = require('./tiny-react.cjs');

const now = Date.parse('2026-12-24T01:00:00Z');
const at = hours => new Date(now + hours * 3600000).toISOString();
const session = (usedPercent, hours, id = 'five_hour') => ({ id, kind: 'session', label: 'Session', usedPercent, resetsAt: at(hours), windowDurationMins: 300 });
const weekly = (usedPercent, hours, id = 'seven_day') => ({ id, kind: 'weekly', label: 'Weekly', usedPercent, resetsAt: at(hours), windowDurationMins: 10080 });
const account = (instanceId, driver, displayName, windows, more) => ({ instanceId, driver, displayName, usageLimits: { windows }, ...more });
const claude = account('claudeAgent', 'claudeAgent', 'Claude', [session(3, 2.5), weekly(40, 72)]);
const work = account('a', 'codex', 'Work', [session(0, 5), weekly(100, 68)], { accentColor: '#fff26f' });
const home = account('b', 'codex', 'Home', [session(0, 5), weekly(40, 84)]);

const draw = (providers, { active = '', used = false, groupBy = 'limit', onGroupByChange } = {}) => mount(props => AllCodexUsage(props, {
  getProviders: () => providers, useShowUsed: () => used, Section: 'div', NativeUsage: 'native', Icon: 'icon', runtime, now, groupBy, onGroupByChange,
}), { providerInstanceId: active });
// Each bar holds its text twice: on the filled part and beside it.
const once = node => Array.isArray(node) ? node.map(once) : !node?.props || node.props.className === 't3-router-limit-fill' ? node?.props ? null : node
  : { ...node, props: { ...node.props, children: once(node.props.children) } };
const limits = view => view.find('t3-router-limit').map(limit => text(once(limit)));
const bars = view => view.find('t3-router-limit-bar').map(bar => bar.props['aria-label']);

test('each limit shows what is left, the time until its reset and the pace', () => {
  const view = draw([claude], { active: 'claudeAgent' });
  assert.deepEqual(view.find('t3-router-limits').map(section => section.props['aria-label']), ['Claude usage']);
  // The name of a single account would repeat the heading.
  assert.deepEqual(limits(view), ['Session 97% left ↻ 2h 30m', 'Weekly 60% left ↻ 3d 0h']);
  assert.match(bars(view)[0], /^Claude: 97% left, Active in this chat, Resets .+, Even pace: 50% left by now$/);
  assert.match(view.find(node => node.props.role === 'img' && /pace/i.test(node.props.title))[0].props.title, /^Under pace/);
  assert.equal(view.find(node => node.type === 'native').length, 0, 'limits are not listed twice');
});

test('accounts of one provider share a card with their average', () => {
  const view = draw([work, home]);
  // A used-up week leaves nothing of the session either.
  assert.deepEqual(limits(view), [
    'Session 50% left Home 100% ↻ 5h 0m Work 0% ↻ 2d 20h ↻ +50% in 2d 20h',
    'Weekly 30% left Work 0% ↻ 2d 20h Home 60% ↻ 3d 12h ↻ +50% in 2d 20h',
  ]);
  const [, exhausted] = view.find('t3-router-limit-bar');
  assert.equal(exhausted.props.style['--account-color'], '#fff26f');
  assert.equal(view.find('t3-router-limit-fill')[1].props.style.clipPath, 'inset(0 100% 0 0)');
  assert.equal(limits(draw([work, home], { used: true }))[1], 'Weekly 70% used Work 100% ↻ 2d 20h Home 40% ↻ 3d 12h ↻ +50% in 2d 20h');
});

test('a sign-in used twice counts once, and plans count by size', () => {
  const auth = { email: 'a@b.c', workspaceId: 'w' };
  const twice = draw([{ ...work, auth }, { ...work, instanceId: 'c', displayName: 'Copy', auth }, home]);
  assert.match(limits(twice)[1], /30% left/);
  assert.match(twice.text(), /Same sign-in: Work, Copy/);
  const plan = (provider, label) => ({ ...provider, auth: { label } });
  const sized = draw([plan(work, 'ChatGPT Plus Subscription'), plan(home, 'ChatGPT Pro 100 Subscription')]);
  assert.match(limits(sized)[1], /50% left .* \+17% in 2d 20h/);
});

test('Antigravity keeps its two families of models apart', () => {
  const none = { ...session(0, 0, '3p-5h'), label: 'Claude and GPT session', resetsAt: undefined };
  const view = draw([account('g', 'antigravity', 'G', [none, weekly(10, 72, 'gemini-weekly'), session(4, 1, 'gemini-5h')])]);
  assert.deepEqual(limits(view), ['Gemini session 96% left ↻ 1h 0m', 'Gemini weekly 90% left ↻ 3d 0h', 'Claude and GPT session 100% left']);
});

test('banked resets, missing limits and accounts without a card', () => {
  const credit = { ...claude, usageLimits: { ...claude.usageLimits, resetCredits: { availableCount: 1 } } };
  const gateway = account('gateway', 'claudeAgent', 'Openrouter', claude.usageLimits.windows);
  gateway.usageLimits.unavailable = { reason: 'unsupported' };
  const view = draw([credit, gateway, { instanceId: 'idle', driver: 'codex', displayName: 'No report' }], { active: 'gateway' });
  assert.match(limits(view)[0], /↻ 2h 30m · 1$/);
  assert.match(view.text(), /Limits unavailable: No report/);
  assert.ok(!view.text().includes('Openrouter'));
  assert.equal(view.find(node => node.type === 'native').length, 1, 'T3 shows the limits of the others itself');
});

test("the patch puts the cards in T3's Thread Details and keeps the time current", () => {
  const code = patched(patchUsageBars, { rename: name => 't3_' + name }).ChatView;
  assert.match(code, /n\.usage\?\(0,t3_jsx\.jsx\)\(RouterUsage,\{/);
  let run, stopped = false;
  const usage = Function('t3_react', 't3_jsx', 't3_visible', 't3_useValue', 't3_config', 't3_none', 't3_useSetting', 't3_showUsed', 't3_section', 't3_usage', 't3_icon', 'setInterval', 'clearInterval',
    code.slice(code.indexOf('function AllCodexUsage')) + '\nreturn RouterUsage;')(
    React, runtime, list => list, () => [claude], { providersValueAtom: () => null }, [], () => false, null, 'div', 'native', 'icon', callback => { run = callback; }, () => { stopped = true; });
  const view = mount(usage, { providerInstanceId: 'claudeAgent' });
  assert.equal(limits(view).length, 2);
  const before = view.tree;
  run();
  assert.notEqual(view.tree, before);
  view.unmount();
  assert.ok(stopped);
});

test('by-account mode groups limits under each account name in provider cards', () => {
  const monthly = { id: 'monthly', kind: 'monthly', label: 'Monthly', usedPercent: 11, resetsAt: at(24 * 28), windowDurationMins: 43200 };
  const free = account('c', 'codex', 'Free', [monthly]);
  const idle = { instanceId: 'd', driver: 'codex', displayName: 'No report' };
  const view = draw([claude, work, home, free, idle], { active: 'a', groupBy: 'account' });
  assert.deepEqual(view.find('t3-router-limits').map(section => section.props['aria-label']), ['Codex usage', 'Claude usage']);
  const accounts = view.find('t3-router-account');
  assert.deepEqual(accounts.map(node => text(once(node))), [
    'Work Session 0% left ↻ 2d 20h Weekly 0% left ↻ 2d 20h',
    'Home Session 100% left ↻ 5h 0m Weekly 60% left ↻ 3d 12h',
    'Free Monthly 89% left ↻ 28d 0h',
    'Claude Session 97% left ↻ 2h 30m Weekly 60% left ↻ 3d 0h',
  ]);
  const heads = view.find('t3-router-account-head');
  assert.deepEqual(heads.map(node => [text(node), node.props['data-active']]), [
    ['Work', true],
    ['Home', false],
    ['Free', false],
    ['Claude', false],
  ]);
  // Bars do not repeat the account name in by-account mode, and silent accounts stay in the footer note.
  assert.equal(view.find('t3-router-limit-name').length, 0);
  assert.match(view.text(), /Limits unavailable: No report/);
  const buttons = view.find(node => node.type === 'button');
  assert.deepEqual(buttons.map(b => [text(b), b.props['aria-pressed']]), [['by limit', false], ['by account', true]]);
});

test('toggling usage order switches layout and saves the choice in localStorage', () => {
  const code = patched(patchUsageBars, { rename: name => 't3_' + name }).ChatView;
  const saved = new Map();
  const storage = {
    getItem: key => saved.has(key) ? saved.get(key) : null,
    setItem: (key, value) => saved.set(key, String(value)),
    removeItem: key => saved.delete(key),
  };
  const makeUsage = () => Function('t3_react', 't3_jsx', 't3_visible', 't3_useValue', 't3_config', 't3_none', 't3_useSetting', 't3_showUsed', 't3_section', 't3_usage', 't3_icon', 'setInterval', 'clearInterval', 'localStorage',
    code.slice(code.indexOf('function AllCodexUsage')) + '\nreturn RouterUsage;')(
    React, runtime, list => list, () => [work, home], { providersValueAtom: () => null }, [], () => false, null, 'div', 'native', 'icon', () => 1, () => {}, storage);
  const view = mount(makeUsage(), { providerInstanceId: 'a' });
  assert.equal(view.find('t3-router-account').length, 0);
  const [, byAccountBtn] = view.find(node => node.type === 'button');
  byAccountBtn.props.onClick();
  assert.equal(saved.get('t3-router-usage-order'), 'account');
  assert.deepEqual(view.find('t3-router-account-head').map(text), ['Work', 'Home']);
  view.unmount();

  // Re-mounting restores by-account from localStorage and switching back clears it.
  const reopened = mount(makeUsage(), { providerInstanceId: 'a' });
  assert.deepEqual(reopened.find('t3-router-account-head').map(text), ['Work', 'Home']);
  const [byLimitBtn] = reopened.find(node => node.type === 'button');
  byLimitBtn.props.onClick();
  assert.equal(saved.has('t3-router-usage-order'), false);
  assert.equal(reopened.find('t3-router-account').length, 0);
  reopened.unmount();
});
