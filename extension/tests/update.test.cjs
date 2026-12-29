const test = require('node:test');
const assert = require('node:assert/strict');
const { spawn, spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { fingerprintTree } = require('../archive.cjs');
const { applyFeatures, features } = require('../patches/features.cjs');
const { buildInterface } = require('../prepare.cjs');
const { watchInstall } = require('../update.cjs');
const { places, patched } = require('./t3-code.cjs');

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

// The places are not a program, so these tests skip the syntax check.
const without = (name, text) => ({ files: { ...places, [name]: places[name].filter(place => !place.includes(text)) } });
const apply = (options, more) => {
  let missing;
  const files = patched(root => { missing = applyFeatures(root, { valid: () => true, ...more }); }, options);
  return { files, missing: missing.map(({ id }) => id), reasons: missing.map(({ reason }) => reason) };
};

test('a feature that does not fit is left out and the others stay', () => {
  assert.deepEqual(apply().missing, []);
  const rail = apply(without('ReadOnlyThreadTimeline', 'historyControls'));
  assert.deepEqual(rail.missing, ['rail']);
  assert.doesNotMatch(rail.files.ReadOnlyThreadTimeline, /RouterPrompt/);
  assert.match(rail.files.ReadOnlyThreadTimeline, /RouterWorkingTarget/);
  assert.match(rail.files.ChatView, /routerPrepare/);
  const routing = apply(without('ChatView', 'multipleModelSelections'));
  assert.deepEqual(routing.missing, ['routing']);
  // It changes two files. Neither keeps a part of it.
  assert.doesNotMatch(routing.files.ownerWindow + routing.files.ChatView, /routerInspect|routerPrepare/);
});

test('features that use a missing one are left out with it', () => {
  const { missing, files, reasons } = apply(without('ChatView', 'turnNavigationRef'));
  assert.deepEqual(missing, ['running', 'row', 'details', 'line', 'pick', 'background']);
  assert.match(reasons[1], /It needs: account, model and effort of a chat/);
  assert.doesNotMatch(files.ChatView, /RouterThread|RouterComposer/);
  assert.match(files.ChatView, /RouterUsage/);
});

test('a feature that makes a file invalid is found and taken out', () => {
  const list = [...features, { id: 'bad', label: 'bad', run: root => {
    for (const name of fs.readdirSync(path.join(root, 'assets'))) if (name.startsWith('ChatView')) fs.appendFileSync(path.join(root, 'assets', name), 'BROKEN');
  } }];
  const { missing, files } = apply({}, { list, valid: file => !fs.readFileSync(file, 'utf8').includes('BROKEN') });
  assert.deepEqual(missing, ['bad']);
  assert.match(files.ChatView, /routerPrepare/);
});

test('the watcher waits for a finished update, retries, and gives up on one build only', async () => {
  let stamp = 'one', built = 'one', works = true, rebuilt = 0, gaveUp = 0;
  const check = watchInstall({
    stamp: () => stamp, built: () => built, attempts: 2, giveUp: () => { gaveUp++; },
    rebuild: async () => { rebuilt++; if (!works) throw Error('no'); built = stamp; },
  });
  const run = async (...stamps) => { for (stamp of stamps) await check(); };
  await run('one', 'one', 'one');
  assert.equal(rebuilt, 0);
  await run(null, 'half', 'two', null, 'two');
  assert.equal(rebuilt, 0, 'files that still change are not read');
  await run('two', 'two');
  assert.equal(rebuilt, 1);
  works = false;
  await run('three', 'three', 'three', 'three', 'three');
  assert.deepEqual([rebuilt, gaveUp], [3, 1]);
  works = true;
  await run('four', 'four');
  assert.deepEqual([rebuilt, built], [4, 'four']);
});

/** Writes an archive. Files whose name matches `beside` go in the folder next to it, as T3 does with large ones. */
function archive(target, files, beside = /$^/) {
  const data = [];
  let offset = 0;
  const root = { files: {} };
  for (const [name, text] of Object.entries(files)) {
    const parts = name.split('/'), last = parts.pop(), body = Buffer.from(text);
    const folder = parts.reduce((entry, part) => entry.files[part] ??= { files: {} }, root);
    if (beside.test(name)) {
      folder.files[last] = { size: body.length, unpacked: true };
      fs.mkdirSync(path.join(target + '.unpacked', ...parts), { recursive: true });
      fs.writeFileSync(path.join(target + '.unpacked', name), body);
      continue;
    }
    folder.files[last] = { size: body.length, offset: String(offset) };
    data.push(body);
    offset += body.length;
  }
  const json = Buffer.from(JSON.stringify(root));
  const header = Buffer.alloc(16);
  header.writeUInt32LE(4, 0); header.writeUInt32LE(json.length + 8, 4); header.writeUInt32LE(json.length + 4, 8); header.writeUInt32LE(json.length, 12);
  fs.writeFileSync(target, Buffer.concat([header, json, ...data]));
}

test('account usage alone changes one file and needs no router', () => {
  const box = fs.mkdtempSync(path.join(os.tmpdir(), 'router-usage-'));
  try {
    const files = new Map([['index.html', Buffer.from('<html><head></head></html>')], ...Object.entries(places)
      .map(([name, code]) => [`assets/${name}-1.js`, Buffer.from('/*' + code.join('\n').replace(/«(\w+)»/g, '$1') + '*/')])]);
    const make = plain => buildInterface({ version: '1', files, fingerprint: 'f' }, { port: 1, token: 't', only: 'usage' }, plain);
    const { files: page, missing } = make();
    assert.deepEqual(missing, []);
    const changed = [...files.keys()].filter(name => name.startsWith('assets/') && !page.get(name).equals(files.get(name)));
    assert.deepEqual(changed, ['assets/ChatView-1.js']);
    assert.match(page.get(changed[0]).toString(), /RouterUsage/);
    assert.doesNotMatch(page.get(changed[0]).toString(), /routerPrepare|RouterComposer/);
    assert.deepEqual([...page.keys()].filter(name => name.startsWith('router-')).sort(), ['router-gateway.mjs', 'router-panel.css', 'router-recover.js']);
    assert.doesNotMatch(page.get('index.html').toString(), /router-composer/);
    assert.deepEqual(make(true).missing.map(({ id }) => id), ['usage']);

    // T3's other settings stay, and only a folder of ours is taken out again.
    const settings = path.join(box, 'desktop-settings.json'), read = () => JSON.parse(fs.readFileSync(settings, 'utf8'));
    const run = (...args) => assert.equal(spawnSync(process.execPath, [path.join(__dirname, '../prepare.cjs'), ...args]).status, 0);
    fs.writeFileSync(settings, '\uFEFF{"updateChannel":"nightly"}');
    run('--select', settings, path.join(box, 'bundles', 'one', 'frontend'));
    assert.deepEqual(read(), { updateChannel: 'nightly', customFrontend: { directory: path.join(box, 'bundles', 'one', 'frontend') } });
    run('--deselect', settings, path.join(box, 'other'));
    assert.ok(read().customFrontend);
    run('--deselect', settings, path.join(box, 'bundles'));
    assert.deepEqual(read(), { updateChannel: 'nightly' });
  } finally { fs.rmSync(box, { recursive: true, force: true }); }
});

test('an update of T3 Code rebuilds the page in place', { timeout: 60000 }, async t => {
  const box = fs.mkdtempSync(path.join(os.tmpdir(), 'router-update-'));
  const resources = path.join(box, 'resources'), bundle = path.join(box, 'bundle'), page = path.join(bundle, 'frontend');
  let service;
  t.after(async () => {
    if (service && service.exitCode === null) { const gone = new Promise(resolve => service.once('exit', resolve)); service.kill(); await gone; }
    fs.rmSync(box, { recursive: true, force: true, maxRetries: 5 });
  });
  // Real code around the places would make them valid. A comment does that here.
  const script = name => '/*' + places[name].join('\n').replace(/«(\w+)»/g, '$1') + '*/';
  const release = (version, changes = {}) => {
    const files = Object.fromEntries(Object.keys(places).map(name => [`assets/${name}-${version}.js`, script(name)]));
    const client = { 'index.html': `<html><head></head>${version}</html>`, 'fonts/a.txt': 'font', ...files, ...changes };
    fs.mkdirSync(resources, { recursive: true });
    archive(path.join(resources, 'app.asar'), { 'package.json': JSON.stringify({ version }) });
    archive(path.join(resources, 'server.asar'), Object.fromEntries(Object.entries(client).filter(([, text]) => text !== null).map(([name, text]) => ['apps/server/dist/client/' + name, text])), /\.zst$/);
  };
  const config = () => JSON.parse(fs.readFileSync(path.join(bundle, 'bridge.json'), 'utf8'));
  const until = async (what, ready) => { for (let i = 0; i < 150; i++) { try { if (await ready()) return; } catch {} await delay(100); } assert.fail(what); };
  const ask = async body => {
    const { port, token } = config();
    const response = await fetch(`http://127.0.0.1:${port}/panel`, { method: 'POST', headers: { authorization: `Bearer ${token}` }, body: JSON.stringify(body) });
    return [response.status, await response.json()];
  };

  // The bridge uses a new page only after the process that built it has ended.
  const rebuilt = version => until(`the rebuild for ${version}`, async () => config().version === version && (await ask({ action: 'status' }))[0] !== 503);

  release('1.0.0');
  const made = spawnSync(process.execPath, [path.join(__dirname, '../prepare.cjs'), resources, bundle, box, path.join(box, 'none.exe')], { encoding: 'utf8' });
  assert.equal(made.status, 0, made.stderr);
  assert.equal(made.stdout.trim(), page);
  const first = config();
  assert.deepEqual([first.version, first.missing], ['1.0.0', []]);
  fs.writeFileSync(path.join(bundle, 'bridge.json'), JSON.stringify({ ...first, checkEvery: 200 }));
  service = spawn(process.execPath, [path.join(bundle, 'bridge.cjs')], { stdio: 'ignore', windowsHide: true });
  await until('the bridge starts', () => fs.existsSync(path.join(bundle, 'bridge.pid')));

  // Simulate an update that changes the emitted helper calls as well as file names.
  const direct = Object.fromEntries(Object.keys(places).map(name => [
    `assets/${name}-1.0.1.js`, script(name).replace(/\(0,(\w+\.\w+)\)\(/g, '$1('),
  ]));
  release('1.0.1', { ...direct, 'fonts/a.txt': null, 'fonts/large.zst': 'large font' });
  assert.equal((await ask({ action: 'status' }))[0], 503, 'an old page is not used with a new T3 Code');
  await rebuilt('1.0.1');
  assert.deepEqual([config().port, config().token, config().missing], [first.port, first.token, []]);
  assert.match(fs.readFileSync(path.join(page, 'assets/ChatView-1.0.1.js'), 'utf8'), /jsx\.jsx\(RouterUsage,/);
  const names = fs.readdirSync(path.join(page, 'assets'));
  assert.ok(names.every(name => name.endsWith('-1.0.1.js')) && names.length === 4, names.join());
  assert.ok(!fs.existsSync(path.join(page, 'fonts/a.txt')), 'files of the old page are gone');
  assert.equal(fs.readFileSync(path.join(page, 'fonts/large.zst'), 'utf8'), 'large font', 'files beside the archive are included');
  assert.match(fs.readFileSync(path.join(page, 'index.html'), 'utf8'), /ChatView-1\.0\.1\.js\?router=/);

  // Routing has no place any more: the current page of T3 still opens, and says so.
  release('1.0.2', { 'assets/ChatView-1.0.2.js': script('ChatView').replace('multipleModelSelections', 'other') });
  await rebuilt('1.0.2');
  assert.deepEqual(config().missing.map(({ id }) => id), ['routing']);
  assert.match(fs.readFileSync(path.join(page, 'router-gateway.mjs'), 'utf8'), /"missing":\[\{"id":"routing"/);

  // A page that does not open is replaced by T3's own files, once.
  assert.equal((await ask({ action: 'broken', build: 'another page' }))[0], 409);
  assert.equal((await ask({ action: 'broken', build: config().fingerprint }))[0], 200);
  assert.equal(config().missing.length, features.length);
  assert.equal(fs.readFileSync(path.join(page, 'assets/ProviderModelPicker-1.0.2.js'), 'utf8'), script('ProviderModelPicker'));
  assert.equal((await ask({ action: 'broken', build: config().fingerprint }))[0], 409);

  // No page at all: T3 Code starts with its own interface when the folder has none.
  release('1.0.3', { 'index.html': null });
  await until('giving up', () => config().problem && !fs.existsSync(path.join(page, 'index.html')));
  release('1.0.4');
  await rebuilt('1.0.4');
  assert.deepEqual([config().problem, config().plain, config().missing], [undefined, false, []]);
  assert.ok(fs.existsSync(path.join(page, 'index.html')));
});
