const test = require('node:test');
const assert = require('node:assert/strict');
const { routerPromptLabel, RouterPromptRail } = require('../patches/prompt-rail.cjs');
const { React, runtime, mount, text } = require('./tiny-react.cjs');

test('the list shows the first line of a prompt that has text', () => {
  const labels = {
    'Fix the date filter\n\nIt is slow the second time.': 'Fix the date filter',
    '\n\n   \r\nSecond line first\r\nThird': 'Second line first',
    '## Tests\nAdd tests for an empty range': 'Tests',
    '- [x] done\n- open': '[x] done',
    '> **Note:** see `orders_filter` in [the guide](https://example.com/a_b)': 'Note: see orders_filter in the guide',
    '```js\nconst a = 1;\n```\nWhat does this do?': 'const a = 1;',
    'Ultrathink:\nPlan the release': 'Plan the release',
    'See #12, C# and snake_case_name: a > b, 2 * 3 * 4, *.js': 'See #12, C# and snake_case_name: a > b, 2 * 3 * 4, *.js',
    '![A frozen page](freeze.png)': 'A frozen page',
    '![](data:image/png;base64,AAAA)': 'Attachment',
    '': 'Attachment',
  };
  for (const [prompt, label] of Object.entries(labels)) assert.equal(routerPromptLabel(prompt), label, JSON.stringify(prompt));
  assert.equal(routerPromptLabel(undefined), 'Attachment');
});

test('a long first line is cut, also in a very long prompt', () => {
  const label = routerPromptLabel('word '.repeat(200000));
  assert.ok(label.length <= 160 && label.endsWith('word…'), label);
  assert.equal(routerPromptLabel('x'.repeat(160)), 'x'.repeat(160));
});

const prompts = (...names) => names.map((id, i) => ({ id, rowIndex: i * 2, userText: 'Prompt ' + id, assistantText: null }));
function rail(changes = {}) {
  const ref = {}, chosen = [], stripMap = new Map(), scrolled = [];
  const view = mount(props => RouterPromptRail(props, { React, runtime, label: routerPromptLabel }), {
    ref, scrollNode: { scrollBy: ({ top }) => scrolled.push(top) }, stripMap,
    items: prompts('a', 'b', 'c'), onSelect: item => chosen.push(item.id), ...changes,
  });
  const arrow = name => view.find(node => node.props['aria-label'] === name + ' prompt')[0].props;
  const button = name => view.find('t3-router-' + name)[0]?.props;
  const entries = () => view.find(node => node.type === 'button' && node.props.children?.[1]?.props?.dir === 'auto');
  const ticks = () => view.find('t3-router-ticks')[0].props.children;
  return { view, ref, chosen, stripMap, scrolled, arrow, button, entries, ticks, count: () => text(button('count').children) };
}

test('the rail starts with the second prompt', () => {
  assert.equal(rail({ items: [] }).view.tree, null);
  assert.equal(rail({ items: prompts('a') }).view.tree, null);
  assert.equal(rail({ items: prompts('a', 'b') }).ticks().length, 2);
});

test('T3 tells the rail which prompt is on screen', () => {
  const { ref, count, button, arrow, ticks } = rail();
  assert.equal(count(), '– /3');
  assert.ok(arrow('Previous').disabled && arrow('Next').disabled, 'no place yet');
  ref.current.setCurrentIndex(1);
  assert.equal(count(), '2 /3');
  assert.match(button('count')['aria-label'], /^Prompt 2 of 3\./);
  assert.deepEqual(ticks().map(tick => tick.props['data-current']), [false, true, false]);
  assert.ok(!arrow('Previous').disabled && !arrow('Next').disabled);
  ref.current.setAtEnd(true);
  assert.ok(!arrow('Previous').disabled && arrow('Next').disabled, 'nothing below the end of the chat');
});

test('arrows, ticks, list and T3\'s own shortcuts go to a prompt', () => {
  const { view, ref, chosen, arrow, ticks, entries } = rail();
  assert.equal(ref.current.step('next'), false);
  ref.current.setCurrentIndex(1);
  arrow('Previous').onClick();
  arrow('Next').onClick();
  assert.equal(ref.current.step('previous'), true);
  assert.equal(ref.current.step('next'), true);
  ticks()[2].props.onClick();
  view.tree.props.onMouseEnter();
  entries()[0].props.onClick();
  assert.deepEqual(chosen, ['a', 'c', 'a', 'c', 'c', 'a']);
  ref.current.setCurrentIndex(0);
  assert.equal(ref.current.step('previous'), false);
  assert.equal(chosen.length, 6);
});

test('the list opens on demand and marks the current prompt', () => {
  const { view, ref, button, entries } = rail();
  ref.current.setCurrentIndex(2);
  assert.equal(entries().length, 0);
  button('count').onClick();
  assert.deepEqual(entries().map(entry => text(entry)), ['1 Prompt a', '2 Prompt b', '3 Prompt c']);
  assert.deepEqual(entries().map(entry => entry.props['aria-current']), [undefined, undefined, 'true']);
  assert.ok(!button('earlier'), 'the chat is complete');
  let stopped = 0;
  view.tree.props.onKeyDown({ key: 'Escape', stopPropagation: () => stopped++ });
  assert.equal(entries().length, 0);
  view.tree.props.onKeyDown({ key: 'Escape', stopPropagation: () => stopped++ });
  assert.equal(stopped, 1, 'a closed list leaves Escape to T3');
  view.tree.props.onMouseEnter();
  view.tree.props.onBlur({ currentTarget: { contains: () => true }, relatedTarget: {} });
  assert.equal(entries().length, 3, 'the focus moved inside the list');
  view.tree.props.onMouseLeave();
  assert.equal(entries().length, 0);
});

test('T3 finds the marks of the prompts on screen', () => {
  const { stripMap, ticks } = rail();
  const [first, again] = [{}, {}];
  const remove = ticks()[1].props.ref(first);
  assert.equal(stripMap.get('b'), first);
  ticks()[1].props.ref(again);
  remove();
  assert.equal(stripMap.get('b'), again, 'an old mark never removes a new one');
});

test('scrolling over the rail scrolls the chat', () => {
  const { view, scrolled } = rail();
  view.find('t3-router-rail')[0].props.onWheel({ deltaY: 120 });
  assert.deepEqual(scrolled, [120]);
});

test('a chat that T3 has loaded in part says so and can load the rest', () => {
  let asked = 0;
  const onLoadEarlier = (...given) => { assert.equal(given.length, 0); asked += 1; };
  const history = changes => ({ hasMoreHistory: true, loading: false, error: null, onLoadEarlier, ...changes });
  const { view, ref, count, button } = rail({ history: history() });
  ref.current.setCurrentIndex(1);
  assert.equal(count(), '2 /3+');
  assert.match(button('count')['aria-label'], /^Prompt 2 of the last 3\./);
  view.tree.props.onMouseEnter();
  assert.equal(button('earlier').children, 'Load earlier prompts');
  assert.equal(asked, 0);
  // One click brings every page, one at a time.
  button('earlier').onClick();
  for (const page of [1, 2, 3]) {
    assert.equal(asked, page);
    view.update({ history: history({ loading: true }) });
    assert.equal(button('earlier').children, 'Loading…');
    assert.equal(asked, page);
    if (page < 3) view.update({ history: history() });
  }
  button('earlier').onClick();
  assert.equal(asked, 3, 'a second click while loading asks for nothing');
  view.update({ history: history({ hasMoreHistory: false }) });
  assert.equal(count(), '2 /3');
  assert.ok(!button('earlier'));
  view.update({ history: history() });
  assert.equal(asked, 3, 'only after a click');
  assert.ok(rail({ items: prompts('a'), history: history() }).view.tree, 'one loaded prompt is not the only one');
});

test('loading stops after an error and never goes on in another chat', () => {
  for (const change of [{ error: 'offline' }, { onLoadEarlier: () => assert.fail('another chat') }]) {
    let asked = 0;
    const history = { hasMoreHistory: true, loading: false, error: null, onLoadEarlier: () => { asked += 1; } };
    const { view, button } = rail({ history });
    view.tree.props.onMouseEnter();
    button('earlier').onClick();
    view.update({ history: { ...history, ...change } });
    view.update({ history: { ...history } });
    assert.equal(asked, 1);
  }
});

test('totals over four characters use small digits', () => {
  const long = Array.from({ length: 110 }, (_, i) => 'p' + i);
  const small = changes => rail(changes).button('count').children[1].props['data-long'];
  assert.equal(small({ items: prompts(...long) }), false);
  assert.equal(small({ items: prompts(...long), history: { hasMoreHistory: true, onLoadEarlier() {} } }), true);
});
