const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const { patched } = require('./t3-code.cjs');
const { patchSubmission } = require('../patches/submission.cjs');

// The generated adapter, without needing T3's own files.
const expression = patched(patchSubmission).ChatView.match(/existing:([^,]+),attachments:/)[1];

for (const exists of [false, true]) {
  test(`${exists ? 'server thread is inspected' : 'local draft is not loaded as a server thread'}`, async () => {
    const existing = vm.runInNewContext(expression, { isServer: exists, isDraft: !exists });
    const { makeSubmissionRouter } = await import('../submission.mjs');
    let reads = 0;
    const prepare = makeSubmissionRouter({
      request: async ({ action }) => ({ enabled: action === 'enabled' }),
      report() {},
    });
    await prepare({
      id: 'message', thread: 'thread', environment: 'env', workspace: 'project',
      prompt: 'Build a visual map', existing,
      sender: { instanceId: 'codex', model: 'model' },
      native: { read: async () => {
        reads++;
        if (!exists) throw Error('Failed to load orchestration V2 thread');
        return { runs: [] };
      } },
    });
    assert.equal(reads, exists ? 1 : 0);
  });
}
