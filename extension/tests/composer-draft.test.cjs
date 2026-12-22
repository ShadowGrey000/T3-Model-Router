const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

const source = fs.readFileSync(require.resolve('../composer.js'), 'utf8');
const lookup = source.slice(source.indexOf('function composerDraft('), source.indexOf('function reviewEnhancement('));

function resolve(entries, pathname, sideThread, hash = '') {
  const context = {
    window: { __routerDrafts: entries },
    location: { pathname, hash },
    root: { closest: () => sideThread ? { getAttribute: () => sideThread } : null },
  };
  return vm.runInNewContext(lookup + '\ncomposerDraft(root)', context);
}

test('new chat finds its draft key even when its future thread ID is different', () => {
  const draft = { key: 'draft-1', thread: 'future-thread', project: 'project', read: () => 'Existing prompt' };
  const other = { key: 'draft-2', thread: null };
  assert.equal(resolve([draft, other], '/draft/draft-1'), draft);
  assert.equal(resolve([draft, other], '/', undefined, '#/draft/draft-1?tab=chat'), draft);
});

test('thread and side chat lookups stay scoped to their own draft', () => {
  const main = { key: {}, thread: 'main' };
  const side = { key: {}, thread: 'side' };
  assert.equal(resolve([main, side], '/env/main'), main);
  assert.equal(resolve([main, side], '/draft/other', 'side'), side);
});

test('missing draft never borrows text from another chat', () => {
  assert.equal(resolve([{ key: 'old', thread: null }], '/draft/new'), undefined);
  assert.equal(resolve([{ key: 'old', thread: null }], '/env/new'), undefined);
});

test('draft route IDs are decoded before matching the store key', () => {
  const draft = { key: 'draft with space', thread: 'future' };
  assert.equal(resolve([draft], '/draft/draft%20with%20space'), draft);
});
