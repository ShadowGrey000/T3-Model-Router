const { execFile } = require('node:child_process');
const { readFileSync, rmSync, writeFileSync } = require('node:fs');
const { createServer } = require('node:http');
const { join } = require('node:path');
const { timingSafeEqual } = require('node:crypto');
const { installStamp, watchInstall } = require('./update.cjs');

// Switches the panel may change, with the values each one accepts.
const features = {
  modelRouting: ['--model-routing', [true, false]],
  quotaRerouting: ['--quota-rerouting', [true, false]],
  allowProviderChange: ['--allow-provider-change', [true, false]],
  fallback: ['--fallback', ['Off', 'Ask', 'Automatic']],
};
/** CLI arguments for a change to the defaults of every project, or undefined for other actions. */
function modeCommand(request) {
  const pick = (flag, value, allowed, message) => {
    if (!allowed.includes(value)) throw new Error(message);
    return ['mode', flag, String(value)];
  };
  switch (request.action) {
    case 'autoRoute': return pick('--auto-route', request.enabled, [true, false], 'Expected a routing switch value');
    case 'routingMode': return pick('--routing-mode', request.routingMode, ['Prompt', 'Auto', 'Mission'], 'Expected Prompt, Auto or Mission');
    case 'accountRouting': return pick('--account-routing', request.accountRouting, ['Off', 'Ai', 'Custom'], 'Expected Off, Ai or Custom');
    case 'primaryAccount': {
      if (!Array.isArray(request.order) || !request.order.length ||
          !request.order.every(v => typeof v === 'string' && /^[A-Za-z0-9_.:-]{1,80}$/.test(v))) {
        throw new Error('Invalid account order');
      }
      return ['mode', '--account-routing', 'Off', '--order', request.order.join(',')];
    }
    case 'modelPreset': return pick('--model-preset', request.modelPreset,
      ['Default', 'Auto', 'Custom', 'Light', 'Medium', 'High', 'Ultra', 'Max'], 'Unknown model preset');
    case 'effortPreset': return pick('--effort-preset', request.effortPreset,
      ['Default', 'Auto', 'Custom', 'Lower', 'Higher', 'Extra', 'Ultra', 'Max'], 'Unknown effort preset');
    case 'feature': {
      if (!Object.hasOwn(features, request.name)) throw new Error('Unknown router feature');
      const [flag, allowed] = features[request.name];
      return pick(flag, request.value, allowed, 'Unknown value for this router feature');
    }
  }
}
module.exports = { modeCommand };
if (require.main !== module) return;

const settings = join(__dirname, 'bridge.json');
let config = JSON.parse(readFileSync(settings, 'utf8'));
const origin = 't3code://app';
const operations = new Set(['status', 'selectProfile', 'enabled', 'override', 'recover', 'autoRoute', 'routingMode', 'accountRouting', 'primaryAccount', 'modelPreset', 'effortPreset', 'feature', 'openApp', 'broken']);
const submissions = new Set(['enabled', 'status', 'start', 'thinking', 'decision', 'approve', 'next', 'arm', 'observed', 'receipt', 'cancel', 'reviewed', 'rate']);
const enhancements = new Set(['enhance']);
const expected = Buffer.from(`Bearer ${config.token}`);
const active = new Set();

// T3 Code replaces its interface with every update. The copy it loads has to follow, or an old
// page talks to a new T3 Code. T3 Code reloads the page by itself when the copy changes.
function rebuild(...options) {
  return new Promise((resolve, reject) => {
    execFile(process.execPath, [join(__dirname, 'prepare.cjs'), '--rebuild', __dirname, ...options],
      { windowsHide: true, timeout: 120000 }, (error, stdout, stderr) => {
        if (error) return reject(new Error(stderr.trim() || 'The interface could not be rebuilt'));
        config = JSON.parse(readFileSync(settings, 'utf8'));
        resolve();
      });
  });
}
// Without a page in the folder, T3 Code starts with its own interface.
function giveUp(error) {
  config = { ...config, stamp: null, problem: error.message };
  writeFileSync(settings, JSON.stringify(config));
  rmSync(join(__dirname, 'frontend', 'index.html'), { force: true });
}
const checkInstall = watchInstall({
  stamp: () => installStamp(config.resources), built: () => config.stamp, rebuild,
  giveUp: error => { try { giveUp(error); } catch (failure) { console.error(failure.message); } },
});

const server = createServer(async (req, res) => {
  res.setHeader('Cache-Control', 'no-store');
  res.setHeader('Content-Type', 'application/json; charset=utf-8');
  const send = (code, data) => { res.writeHead(code); res.end(JSON.stringify(data)); };
  const submission = req.url === '/submission';
  const enhancement = req.url === '/enhance';
  // Nightly removes Origin from desktop loopback requests. Keep CORS pinned
  // to the app and require the per-install bearer for every data operation.
  if (req.headers.host !== `127.0.0.1:${config.port}` ||
      (req.headers.origin !== undefined && req.headers.origin !== origin) || (!submission && !enhancement && req.url !== '/panel')) {
    return send(403, { error: 'Router panel origin required' });
  }
  res.setHeader('Access-Control-Allow-Origin', origin);
  res.setHeader('Access-Control-Allow-Methods', 'POST');
  res.setHeader('Access-Control-Allow-Headers', 'authorization, content-type');
  if (req.headers['access-control-request-private-network'] === 'true') {
    res.setHeader('Access-Control-Allow-Private-Network', 'true');
  }
  if (req.method === 'OPTIONS') return res.writeHead(204).end();
  const presented = Buffer.from(req.headers.authorization || '');
  if (req.method !== 'POST' || presented.length !== expected.length || !timingSafeEqual(expected, presented)) {
    return send(403, { error: 'Router panel authorization required' });
  }
  let operation;
  try {
    const chunks = [];
    let size = 0;
    for await (const chunk of req) {
      size += chunk.length;
      if (size > (submission ? 256 * 1024 : enhancement ? 128 * 1024 : 4096)) return send(413, { error: 'Router request too large' });
      chunks.push(chunk);
    }
    const request = JSON.parse(Buffer.concat(chunks).toString('utf8'));
    if (!(submission ? submissions : enhancement ? enhancements : operations).has(request?.action)) return send(400, { error: 'Unknown router action' });
    if (config.only && request.action !== 'broken') return send(400, { error: 'Only account usage is installed' });
    const channel = enhancement ? 'enhance' : request.action === 'openApp' ? 'launcher' : 'panel';
    if (!submission && !enhancement && request.action === 'broken') {
      // Only the page that is installed now can ask for this, and only once.
      if (request.build !== config.fingerprint || config.plain || active.has('broken')) return send(409, { error: 'Not the current page' });
      active.add(operation = 'broken');
      await rebuild('--plain');
      return send(200, { rebuilt: true });
    }
    if (!submission) {
      if (active.has(channel)) return send(409, { error: 'Router is handling another request' });
      operation = channel;
      active.add(operation);
      if (request.action !== 'status' && request.workspace !== config.root) {
        return send(409, { error: 'Confirm the router workspace before editing' });
      }
    }
    if (installStamp(config.resources) !== config.stamp) {
      return send(503, { error: config.problem
        ? 'This T3 Code changed too much for the extension. Restart T3 Code to use its own interface, and check for a router update.'
        : 'T3 Code was updated. The router is fitting its interface and reloads it in a few seconds. Then try again.' });
    }
    const modeArgs = submission || enhancement ? undefined : modeCommand(request);
    const command = submission ? ['submission'] : enhancement ? ['enhance'] : modeArgs ||
      (request.action === 'openApp' ? ['open-router'] : ['control-panel']);
    const data = await new Promise((resolve, reject) => {
      const child = execFile(config.cli, ['--root', config.root, ...command, '--json'],
        { windowsHide: true, timeout: enhancement ? 180000 : submission ? 30000 : 8000, maxBuffer: 8 * 1024 * 1024 },
        (error, stdout, stderr) => {
          if (error) reject(new Error(stderr.trim() || 'Router CLI failed'));
          else {
            try { resolve(JSON.parse(stdout)); }
            catch { reject(new Error('Invalid router response')); }
          }
        });
      child.stdin.on('error', () => {});
      child.stdin.end(modeArgs ? undefined : JSON.stringify(request));
    });
    send(200, { ...(modeArgs ? {mode: data} : data), workspace: config.root });
  } catch (error) {
    send(400, { error: error.message });
  } finally {
    if (operation) active.delete(operation);
  }
});
server.requestTimeout = 5000;
server.headersTimeout = 5000;
// A second start, such as the sign-in shortcut, leaves the running bridge alone.
server.on('error', error => { console.error(error.message); process.exit(1); });
server.listen(config.port, '127.0.0.1', () => {
  writeFileSync(join(__dirname, 'bridge.pid'), String(process.pid));
  checkInstall();
  setInterval(checkInstall, config.checkEvery ?? 2000);
});
