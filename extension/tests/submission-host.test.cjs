const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

// Capture the generated host adapter without needing proprietary T3 assets.
// prepare.cjs separately verifies every anchor against the installed build.
function hostAdapter(nightly6627) {
  const source = fs.readFileSync(require.resolve('../patches/submission.cjs'), 'utf8');
  const start = source.indexOf('  const patch = prefix => {');
  const end = source.indexOf('  const owner = patch(', start);
  const replacements = [];
  const expectations = [];
  const context = {
    require, module: { exports: {} },
    capture: prefix => ({
      replace: (anchor, replacement) => replacements.push({ prefix, replacement }),
      expect: text => expectations.push(text),
      finish() {},
    }),
  };
  vm.runInNewContext(source.slice(0, start) + '  const patch = capture;\n' + source.slice(end), context);
  context.module.exports.patchSubmission('unused', nightly6627);
  const injection = replacements.find(item => item.replacement.includes('route=await routerPrepare'));
  const expression = injection.replacement.match(/existing:([^,]+),attachments:/)[1];
  return { expression, expectations };
}

for (const nightly6627 of [false, true]) {
  const build = nightly6627 ? '6627' : '6587';
  for (const exists of [false, true]) {
    test(`${build}: ${exists ? 'server thread is inspected' : 'local draft is not loaded as a server thread'}`, async () => {
      const { expression, expectations } = hostAdapter(nightly6627);
      const bindings = nightly6627 ? { g: exists, _: !exists } : { _: exists, v: !exists };
      assert.ok(expectations.includes(nightly6627
        ? 'isServerThread:g,isLocalDraftThread:_,' : 'isServerThread:_,isLocalDraftThread:v,'));
      const existing = vm.runInNewContext(expression, bindings);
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
}
