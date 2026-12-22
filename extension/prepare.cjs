const fs = require('node:fs');
const path = require('node:path');
const { createHash, randomBytes } = require('node:crypto');
const { createServer } = require('node:net');

// Minified symbols require a known adapter; identical complete frontends can reuse it.
const supported = new Map([
  ['e6cb4d2b6582', '0.1.18-nightly.20261221.6587'],
  ['28f2c2db5c86', '0.1.18-nightly.20261222.6627'],
]);

const { openArchive, frontendFingerprint, resolveProfile } = require('./compatibility.cjs');

function checkBuild(resources) {
  const app = openArchive(path.join(resources, 'app.asar'));
  try {
    const build = JSON.parse(app.read(app.lookup('package.json')));
    return resolveProfile(build, supported,
      supported.has(build.t3codeCommitHash) ? null : frontendFingerprint(resources),
      require('./compatibility-fingerprints.json'));
  } finally {
    app.close();
  }
}

async function prepare() {
  if (process.argv[2] === '--check') return checkBuild(process.argv[3]);
  const [resources, destination, root, cli] = process.argv.slice(2);
  if (![resources, destination, root, cli].every(value => value && path.isAbsolute(value))) {
    throw new Error('Expected absolute paths for resources, destination, router root and router CLI');
  }
  const appPath = path.join(resources, 'app.asar');
  const nightly6627 = checkBuild(resources) === '28f2c2db5c86';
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
    require('./patches/account-limit.cjs').patchPicker(frontend, nightly6627);
    require('./patches/thread-ui.cjs').patchThreadUI(frontend, nightly6627);
    require('./patches/submission.cjs').patchSubmission(frontend, nightly6627);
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
    for (const name of fs.readdirSync(assets).filter(n => /^(ChatView|ProviderModelPicker|ReadOnlyThreadTimeline|ownerWindow)-.*\.js$/.test(n))) {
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
