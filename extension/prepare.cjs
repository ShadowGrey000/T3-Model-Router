const fs = require('node:fs');
const path = require('node:path');
const { createHash, randomBytes } = require('node:crypto');
const { createServer } = require('node:net');

const { spawnSync } = require('node:child_process');
const os = require('node:os');
const { openArchive, frontendFingerprint } = require('./compatibility.cjs');
const { patchPicker } = require('./patches/account-limit.cjs');
const { patchThreadUI } = require('./patches/thread-ui.cjs');
const { patchSubmission } = require('./patches/submission.cjs');

// Builds the extension was tried with. Other builds work when the patches find everything
// they need, and the check then says that the build is untested.
const tested = ['0.1.18-nightly.20261221.6587', '0.1.18-nightly.20261222.6627', '0.1.18-nightly.20261222.6640', '0.1.18-nightly.20261223.6656'];
const patched = /^(ChatView|ProviderModelPicker|ReadOnlyThreadTimeline|ownerWindow)-.*\.js$/;

/** Applies every patch to a copy of the frontend. Throws when a place is missing or not unique. */
function applyPatches(frontend) {
  patchPicker(frontend);
  patchThreadUI(frontend);
  patchSubmission(frontend);
  const assets = path.join(frontend, 'assets');
  for (const name of fs.readdirSync(assets).filter(name => patched.test(name))) {
    const module = path.join(assets, name + '.check.mjs');
    fs.copyFileSync(path.join(assets, name), module);
    try {
      if (spawnSync(process.execPath, ['--check', module]).status !== 0) throw Error('Unsupported T3 Code interface: the patched ' + name + ' is not valid');
    } finally { fs.rmSync(module); }
  }
}

/** Tries the patches on a temporary copy of the files they change. */
function checkBuild(resources) {
  const app = openArchive(path.join(resources, 'app.asar'));
  let version;
  try { version = JSON.parse(app.read(app.lookup('package.json'))).version; } finally { app.close(); }
  const trial = fs.mkdtempSync(path.join(os.tmpdir(), 't3-router-check-'));
  const server = openArchive(path.join(resources, 'server.asar'));
  try {
    const assets = server.lookup('apps/server/dist/client/assets').files;
    fs.mkdirSync(path.join(trial, 'assets'));
    for (const name of Object.keys(assets).filter(name => patched.test(name))) {
      fs.writeFileSync(path.join(trial, 'assets', name), server.read(assets[name]));
    }
    applyPatches(trial);
  } catch (error) {
    throw Error(`The extension does not fit T3 Code ${version}. Restore the bundled frontend and check for a router update. The desktop app and MCP server remain available.\n${error.message}`);
  } finally {
    server.close();
    fs.rmSync(trial, { recursive: true, force: true });
  }
  console.log(tested.includes(version) ? `T3 Code ${version} is supported.`
    : `T3 Code ${version} is newer or older than the tested builds. The extension found everything it needs in it.`);
}

async function prepare() {
  if (process.argv[2] === '--check') return checkBuild(process.argv[3]);
  const [resources, destination, root, cli] = process.argv.slice(2);
  if (![resources, destination, root, cli].every(value => value && path.isAbsolute(value))) {
    throw new Error('Expected absolute paths for resources, destination, router root and router CLI');
  }
  const appPath = path.join(resources, 'app.asar');
  const archive = openArchive(path.join(resources, 'server.asar'));
  try {
    const client = archive.lookup('apps/server/dist/client');
    const tabs = Object.entries(client.files.assets.files).find(([name]) => /^ChatView-.*\.js$/.test(name));
    if (!tabs || !archive.read(tabs[1]).includes('group/details-items')) {
      throw new Error('The thread details host was not found');
    }
    const frontend = path.join(destination, 'frontend');
    fs.mkdirSync(destination);
    function extract(entry, target) {
      fs.mkdirSync(target);
      for (const [name, child] of Object.entries(entry.files)) {
        if (name === '..' || name === '.' || /[\\/:]/.test(name)) throw new Error('Unsafe archive entry');
        const output = path.join(target, name);
        if (child.files) extract(child, output);
        else fs.writeFileSync(output, archive.read(child), { flag: 'wx' });
      }
    }
    extract(client, frontend);
    applyPatches(frontend);
    const slot = createServer();
    const port = await new Promise((resolve, reject) => {
      slot.once('error', reject);
      slot.listen(0, '127.0.0.1', () => resolve(slot.address().port));
    });
    await new Promise(resolve => slot.close(resolve));
    const token = randomBytes(32).toString('hex');
    const config = { port, token, root, cli, appPath, appMtime: fs.statSync(appPath).mtimeMs, frontendFingerprint: frontendFingerprint(resources), serverPath: path.join(resources, 'server.asar'), serverMtime: fs.statSync(path.join(resources, 'server.asar')).mtimeMs };
    fs.writeFileSync(path.join(destination, 'bridge.json'), JSON.stringify(config));
    fs.copyFileSync(path.join(__dirname, 'bridge.cjs'), path.join(destination, 'bridge.cjs'));
    fs.copyFileSync(path.join(__dirname, 'compatibility.cjs'), path.join(destination, 'compatibility.cjs'));
    fs.writeFileSync(path.join(frontend, 'router-gateway.mjs'), `export const gateway = ${JSON.stringify({port, token})};\n`);
    fs.copyFileSync(path.join(__dirname, 'composer.js'), path.join(frontend, 'router-composer.js'));
    fs.copyFileSync(path.join(__dirname, 'submission.mjs'), path.join(frontend, 'router-submission-core.mjs'));
    fs.copyFileSync(path.join(__dirname, 'submission-ui.mjs'), path.join(frontend, 'router-submission.mjs'));
    fs.copyFileSync(path.join(__dirname, 'router.css'), path.join(frontend, 'router-panel.css'));
    const index = path.join(frontend, 'index.html');
    const html = fs.readFileSync(index, 'utf8');
    if (!html.includes('</head>')) throw new Error('Frontend has no document head');
    // Nightly caches hashed assets across custom frontend reloads. Map every
    // importer to the same revision, including lazy routes and shared contexts.
    const assets = path.join(frontend, 'assets');
    const imports = {};
    for (const name of fs.readdirSync(assets).filter(n => patched.test(n))) {
      const hash = createHash('sha256').update(fs.readFileSync(path.join(assets, name))).digest('hex').slice(0, 16);
      imports['/assets/' + name] = '/assets/' + name + '?router=' + hash;
    }
    const map = '<script type="importmap">' + JSON.stringify({imports}) + '</script>';
    if (!html.includes('<head>')) throw Error('Missing frontend head opening tag');
    fs.writeFileSync(index, html.replace('<head>', '<head>' + map).replace('</head>', '<link rel="stylesheet" href="/router-panel.css"><script type="module" src="/router-composer.js"></script></head>'));
    console.log(frontend);
  } finally {
    archive.close();
  }
}

prepare().catch(error => { console.error(error.message); process.exitCode = 1; });
