const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { createHash, randomBytes } = require('node:crypto');
const { createServer } = require('node:net');
const { openArchive, fingerprintTree } = require('./archive.cjs');
const { applyFeatures, features } = require('./patches/features.cjs');
const { locate, marks } = require('./patches/names.cjs');
const { installStamp } = require('./update.cjs');

// Builds the extension was tried with. Other builds work when the patches find everything
// they need, and the check then says that the build is untested.
const tested = ['0.1.18-nightly.20261221.6587', '0.1.18-nightly.20261222.6627', '0.1.18-nightly.20261222.6640', '0.1.18-nightly.20261223.6656', '0.1.19-nightly.20261226.6833', '0.1.19-nightly.20261231.7098'];
const pageFiles = { 'recover.js': 'router-recover.js', 'router.css': 'router-panel.css', 'composer.js': 'router-composer.js', 'chats.mjs': 'router-chats.mjs', 'submission.mjs': 'router-submission-core.mjs', 'submission-ui.mjs': 'router-submission.mjs' };
// With `only: 'usage'` the page gets the limit bars and nothing that needs the router app.
const usagePageFiles = ['recover.js', 'router.css'];
const wanted = only => only ? features.filter(({ id }) => id === only) : features;
const essential = only => only ?? 'routing';

/** Reads the interface of an installed T3 Code: its version, a fingerprint and every file by path. */
function readInterface(resources) {
  const app = openArchive(path.join(resources, 'app.asar'));
  let version;
  try { version = JSON.parse(app.read(app.lookup('package.json'))).version; } finally { app.close(); }
  const server = openArchive(path.join(resources, 'server.asar'));
  try {
    const client = server.lookup('apps/server/dist/client');
    const files = new Map();
    (function collect(entry, folder) {
      for (const [name, child] of Object.entries(entry.files)) {
        if (name === '..' || name === '.' || /[\\/:]/.test(name)) throw Error('Unsafe archive entry');
        if (child.files) collect(child, folder + name + '/');
        else files.set(folder + name, server.read(child));
      }
    })(client, '');
    if (!files.has('index.html')) throw Error('The interface has no page');
    return { version, files, fingerprint: fingerprintTree(server, client).digest('hex') };
  } finally { server.close(); }
}

/** Patches the files that need it, in a temporary folder. Returns them and the features that do not fit. */
function patchInterface(files, only) {
  const names = [...files.keys()].filter(name => /^assets\/[^/]+$/.test(name)).map(name => name.slice(7));
  const read = name => files.get('assets/' + name);
  const chosen = new Set(Object.keys(marks).flatMap(prefix => locate(names, read, prefix)));
  const trial = fs.mkdtempSync(path.join(os.tmpdir(), 't3-router-build-'));
  const file = name => path.join(trial, 'assets', name);
  try {
    fs.mkdirSync(path.join(trial, 'assets'));
    for (const name of chosen) fs.writeFileSync(file(name), read(name));
    const missing = applyFeatures(trial, { list: wanted(only) });
    return { missing, patched: new Map([...chosen].map(name => [name, fs.readFileSync(file(name))]).filter(([name, data]) => !data.equals(read(name)))) };
  } finally { fs.rmSync(trial, { recursive: true, force: true }); }
}

/** Every file of the custom interface. With `plain`, T3's own files stay as they are. */
function buildInterface({ version, files, fingerprint }, { port, token, only }, plain) {
  const { missing, patched } = plain
    ? { missing: wanted(only).map(({ id, label }) => ({ id, label, reason: 'The changed page did not open' })), patched: new Map() }
    : patchInterface(files, only);
  const result = new Map(files);
  const imports = {};
  // Nightly caches hashed assets across custom frontend reloads. Map every
  // importer to the same revision, including lazy routes and shared contexts.
  for (const [name, data] of patched) {
    result.set('assets/' + name, data);
    imports['/assets/' + name] = '/assets/' + name + '?router=' + createHash('sha256').update(data).digest('hex').slice(0, 16);
  }
  for (const [name, target] of Object.entries(pageFiles)) if (!only || usagePageFiles.includes(name)) result.set(target, fs.readFileSync(path.join(__dirname, name)));
  const gateway = { port, token, version, build: fingerprint, missing: missing.map(({ id, label }) => ({ id, label })) };
  result.set('router-gateway.mjs', Buffer.from(`export const gateway = ${JSON.stringify(gateway)};\n`));
  const html = files.get('index.html').toString('utf8');
  if (!html.includes('<head>') || !html.includes('</head>')) throw Error('The page has no document head');
  // recover.js reports a page that did not open because of one of these errors.
  const head = '<script>window.__routerErrors=0;addEventListener("error",e=>{if(e.message||e.target?.tagName==="SCRIPT")window.__routerErrors++},true)</script>' +
    '<script type="importmap">' + JSON.stringify({ imports }) + '</script>';
  const scripts = ['recover', ...only ? [] : ['composer']].map(name => `<script type="module" src="/router-${name}.js"></script>`).join('');
  result.set('index.html', Buffer.from(html.replace('<head>', () => '<head>' + head)
    .replace('</head>', () => '<link rel="stylesheet" href="/router-panel.css">' + scripts + '</head>')));
  return { files: result, missing };
}

/**
 * Makes a folder hold exactly these files. T3 Code reloads the page when index.html changes, so
 * that comes after everything it needs, and files of the old page go last.
 */
function writeInterface(folder, files) {
  const save = (name, data) => {
    const target = path.join(folder, name);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target + '.new', data);
    fs.renameSync(target + '.new', target);
  };
  const same = (name, data) => {
    const target = path.join(folder, name);
    return fs.existsSync(target) && fs.statSync(target).size === data.length && fs.readFileSync(target).equals(data);
  };
  for (const [name, data] of files) if (name !== 'index.html' && !same(name, data)) save(name, data);
  save('index.html', files.get('index.html'));
  for (const name of fs.readdirSync(folder, { recursive: true })) {
    const target = path.join(folder, name);
    if (!files.has(name.replaceAll('\\', '/')) && fs.statSync(target).isFile()) fs.rmSync(target);
  }
}

function saveConfig(bundle, config) {
  const file = path.join(bundle, 'bridge.json');
  fs.writeFileSync(file + '.new', JSON.stringify(config));
  fs.renameSync(file + '.new', file);
}

/** Fits an installed bundle to the T3 Code that is there now. The bridge runs this after an update. */
function rebuild(bundle, plain) {
  const { problem, ...config } = JSON.parse(fs.readFileSync(path.join(bundle, 'bridge.json'), 'utf8'));
  const stamp = installStamp(config.resources);
  const current = readInterface(config.resources);
  const complete = !problem && config.fingerprint === current.fingerprint;
  if (plain || !complete) {
    const { files, missing } = buildInterface(current, config, plain);
    writeInterface(path.join(bundle, 'frontend'), files);
    Object.assign(config, { fingerprint: current.fingerprint, missing, plain });
  }
  if (installStamp(config.resources) !== stamp) throw Error('T3 Code changed while its interface was read');
  saveConfig(bundle, { ...config, stamp, version: current.version });
}

function requireFit(version, missing, only) {
  const gap = missing.find(({ id }) => id === essential(only));
  if (gap) throw Error(`${only ? 'Account usage' : 'The extension'} does not fit T3 Code ${version}. Check for a router update.${only ? '' : ' The desktop app and MCP server remain available.'}\n${gap.reason}`);
}

/** Tries the patches without changing anything. */
function checkBuild(resources, only) {
  const current = readInterface(resources);
  const { missing } = patchInterface(current.files, only);
  requireFit(current.version, missing, only);
  if (missing.length) {
    console.log(`T3 Code ${current.version} fits, except for: ${missing.map(({ label }) => label).join(', ')}. These are left out.`);
    for (const { label, reason } of missing) console.log(`  ${label}: ${reason}`);
  } else console.log(tested.includes(current.version) ? `T3 Code ${current.version} is supported.`
    : `T3 Code ${current.version} passed all requested patch checks. Live chat behavior is unverified on this build.`);
}

async function install(resources, bundle, root, cli, only) {
  if (![resources, bundle, ...only ? [] : [root, cli]].every(value => value && path.isAbsolute(value))) {
    throw new Error('Expected absolute paths for resources, destination, router root and router CLI');
  }
  const stamp = installStamp(resources);
  const current = readInterface(resources);
  const slot = createServer();
  const port = await new Promise((resolve, reject) => {
    slot.once('error', reject);
    slot.listen(0, '127.0.0.1', () => resolve(slot.address().port));
  });
  await new Promise(resolve => slot.close(resolve));
  const token = randomBytes(32).toString('hex');
  const { files, missing } = buildInterface(current, { port, token, only });
  requireFit(current.version, missing, only);
  const frontend = path.join(bundle, 'frontend');
  fs.mkdirSync(bundle);
  writeInterface(frontend, files);
  // The bridge rebuilds the interface after an update, so the bundle holds everything that takes.
  for (const name of ['bridge.cjs', 'update.cjs', 'archive.cjs', 'prepare.cjs', 'patches', ...Object.keys(pageFiles)]) {
    fs.cpSync(path.join(__dirname, name), path.join(bundle, name), { recursive: true });
  }
  saveConfig(bundle, { port, token, only, root, cli, resources, stamp, version: current.version, fingerprint: current.fingerprint, missing });
  console.log(frontend);
}

/** Selects a custom interface in T3 Code's desktop settings, or with no folder removes one inside `bundles`. */
function select(file, frontend, bundles) {
  const settings = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8').replace(/^\uFEFF/, '')) : {};
  if (frontend) settings.customFrontend = { directory: frontend };
  else if (path.resolve(settings.customFrontend?.directory ?? '/').toLowerCase().startsWith(path.resolve(bundles).toLowerCase() + path.sep)) delete settings.customFrontend;
  else return;
  fs.writeFileSync(file + '.new', JSON.stringify(settings, null, 2) + '\n');
  fs.renameSync(file + '.new', file);
}

async function main([first, second, third, fourth]) {
  if (first === '--check') return checkBuild(second, third === '--usage' ? 'usage' : undefined);
  if (first === '--usage') return install(second, third, undefined, undefined, 'usage');
  if (first === '--select') return select(second, third);
  if (first === '--deselect') return select(second, null, third);
  if (first === '--rebuild') return rebuild(second, third === '--plain');
  return install(first, second, third, fourth);
}

module.exports = { buildInterface, writeInterface };
if (require.main === module) main(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = 1; });
