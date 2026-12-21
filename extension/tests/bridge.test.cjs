const test = require('node:test');
const assert = require('node:assert/strict');
const { modeCommand } = require('../bridge.cjs');

test('panel switches map to router mode flags', () => {
  const feature = (name, value) => modeCommand({ action: 'feature', name, value });
  assert.deepEqual(feature('modelRouting', false), ['mode', '--model-routing', 'false']);
  assert.deepEqual(feature('quotaRerouting', true), ['mode', '--quota-rerouting', 'true']);
  assert.deepEqual(feature('allowProviderChange', false), ['mode', '--allow-provider-change', 'false']);
  assert.deepEqual(feature('fallback', 'Ask'), ['mode', '--fallback', 'Ask']);
  assert.deepEqual(modeCommand({ action: 'autoRoute', enabled: false }), ['mode', '--auto-route', 'false']);
  assert.deepEqual(modeCommand({ action: 'routingMode', routingMode: 'Auto' }), ['mode', '--routing-mode', 'Auto']);
  assert.deepEqual(modeCommand({ action: 'accountRouting', accountRouting: 'Ai' }), ['mode', '--account-routing', 'Ai']);
  assert.deepEqual(modeCommand({ action: 'primaryAccount', order: ['codex_2', 'codex'] }), ['mode', '--account-routing', 'Off', '--order', 'codex_2,codex']);
  assert.deepEqual(modeCommand({ action: 'modelPreset', modelPreset: 'High' }), ['mode', '--model-preset', 'High']);
  assert.deepEqual(modeCommand({ action: 'effortPreset', effortPreset: 'Higher' }), ['mode', '--effort-preset', 'Higher']);
  for (const name of ['Auto', 'Custom']) {
    assert.deepEqual(modeCommand({ action: 'modelPreset', modelPreset: name }), ['mode', '--model-preset', name]);
    assert.deepEqual(modeCommand({ action: 'effortPreset', effortPreset: name }), ['mode', '--effort-preset', name]);
  }
  assert.equal(modeCommand({ action: 'status' }), undefined);
});

test('unknown switches and values never reach the CLI', () => {
  for (const request of [
    { action: 'feature', name: 'toString', value: true },
    { action: 'feature', name: '--root', value: true },
    { action: 'feature', name: 'modelRouting', value: 'false' },
    { action: 'feature', name: 'fallback', value: '--force' },
    { action: 'autoRoute', enabled: 'yes' },
    { action: 'routingMode', routingMode: 'Other' },
    { action: 'modelPreset' },
    { action: 'effortPreset', effortPreset: 'Huge' },
  ]) assert.throws(() => modeCommand(request), JSON.stringify(request));
});
