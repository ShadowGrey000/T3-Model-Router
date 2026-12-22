const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { fingerprintTree, resolveProfile, installationCompatible } = require('../compatibility.cjs');

const fingerprint = files => fingerprintTree({ read: value => Buffer.from(value) }, { files }).digest('hex');
test('complete frontend fingerprint covers paths, content, additions and nested assets', () => {
  const original = fingerprint({ 'index.html': 'page', assets: { files: { 'chat.js': 'draft' } } });
  assert.equal(original, fingerprint({ assets: { files: { 'chat.js': 'draft' } }, 'index.html': 'page' }));
  for (const files of [
    { 'index.html': 'changed', assets: { files: { 'chat.js': 'draft' } } },
    { 'index.html': 'page', assets: { files: { 'other.js': 'draft' } } },
    { 'index.html': 'page', assets: { files: { 'chat.js': 'draft', 'extra.js': '' } } },
    { 'index.html': 'page' },
  ]) assert.notEqual(fingerprint(files), original);
});

test('future version reuses only a known complete frontend and supported adapter', () => {
  const supported = new Map([['known', 'version']]);
  const future = { t3codeCommitHash: 'future', version: 'next' };
  assert.equal(resolveProfile(future, supported, 'identical', { identical: 'known' }), 'known');
  assert.throws(() => resolveProfile(future, supported, 'changed', { identical: 'known' }), /not compatible/);
  assert.throws(() => resolveProfile(future, supported, 'identical', { identical: 'removed' }), /not compatible/);
});

test('bridge revalidates changes to either archive, caches a match and blocks a mismatch', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'router-compatibility-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const appPath = path.join(root, 'app.asar');
  const serverPath = path.join(root, 'server.asar');
  fs.writeFileSync(appPath, 'app'); fs.writeFileSync(serverPath, 'server');
  const config = { appPath, serverPath, appMtime: 0, serverMtime: 0, frontendFingerprint: 'same' };
  let checks = 0;
  const read = () => { checks++; return 'same'; };
  assert.equal(installationCompatible(config, read), true);
  assert.equal(installationCompatible(config, read), true);
  assert.equal(checks, 1);
  fs.utimesSync(serverPath, new Date(10000), new Date(10000));
  assert.equal(installationCompatible(config, () => 'different'), false);
  assert.equal(installationCompatible(config, read), true);
  fs.utimesSync(appPath, new Date(20000), new Date(20000));
  assert.equal(installationCompatible(config, read), true);
  assert.equal(checks, 3);
});
