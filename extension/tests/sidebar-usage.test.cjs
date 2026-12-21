const test = require('node:test');
const assert = require('node:assert/strict');
const AllCodexUsage = require('../patches/sidebar-usage.cjs');

const runtime = { Fragment: 'fragment', jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
const windows = [
  { id: 'five_hour', kind: 'session', label: 'Session', usedPercent: 3, windowDurationMins: 300 },
  { id: 'seven_day', kind: 'weekly', label: 'Weekly', usedPercent: 40, windowDurationMins: 10080 },
];
const providers = [
  { instanceId: 'claudeAgent', driver: 'claudeAgent', displayName: 'Claude', usageLimits: { windows } },
  { instanceId: 'gateway', driver: 'claudeAgent', displayName: 'Openrouter', usageLimits: { unavailable: true, windows } },
  { instanceId: 'idle', driver: 'claudeAgent', displayName: 'No report' },
];
const render = providerInstanceId => AllCodexUsage({ providerInstanceId }, {
  getProviders: () => providers, useShowUsed: () => false, Section: 'section', NativeUsage: 'native', runtime,
});
const text = tree => JSON.stringify(tree);

test('Claude accounts with reported limits get their own section', () => {
  const tree = render('claudeAgent');
  for (const part of ['Claude usage', '"5h"', '97%', 'Weekly', '60%', 'Active']) assert.ok(text(tree).includes(part), part);
  assert.ok(!text(tree).includes('Openrouter') && !text(tree).includes('No report'));
  assert.ok(!text(tree).includes('"native"'), 'limits are not listed twice');
});

test('accounts without a custom section keep the native usage view', () => {
  assert.ok(text(render('gateway')).includes('"native"'));
});
