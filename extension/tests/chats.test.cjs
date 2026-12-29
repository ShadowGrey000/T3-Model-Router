const test = require('node:test');
const assert = require('node:assert/strict');
const { chatSwitch, setChatSwitch } = require('../chats.mjs');

test('a chat keeps its own switch until it follows the default again', () => {
  const saved = new Map();
  globalThis.localStorage = { getItem: key => saved.get(key) ?? null, setItem: (key, value) => saved.set(key, value) };
  setChatSwitch('one', false);
  setChatSwitch('two', true);
  assert.equal(chatSwitch('one'), false);
  assert.equal(chatSwitch('two'), true);
  assert.equal(chatSwitch('three'), undefined);
  assert.equal(chatSwitch(null, 'one'), false);
  assert.equal(chatSwitch('two', 'one'), true);
  setChatSwitch('one', undefined);
  assert.equal(chatSwitch('one'), undefined);
  saved.set('t3-router-chats', 'damaged');
  assert.doesNotThrow(() => chatSwitch('one'));
});

test('choices still work without browser storage', () => {
  globalThis.localStorage = { getItem() { throw Error('blocked'); }, setItem() { throw Error('blocked'); } };
  setChatSwitch('four', false);
  assert.equal(chatSwitch('four'), false);
});
