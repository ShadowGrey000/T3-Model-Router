const fs = require('node:fs');
const path = require('node:path');
const { createHash } = require('node:crypto');

function openArchive(filename) {
  const fd = fs.openSync(filename, 'r');
  const prefix = Buffer.alloc(16);
  fs.readSync(fd, prefix);
  const header = Buffer.alloc(prefix.readUInt32LE(12));
  fs.readSync(fd, header);
  const tree = JSON.parse(header);
  const offset = 8 + prefix.readUInt32LE(4);
  return {
    lookup(name) {
      return name.split('/').reduce((entry, part) => entry.files[part], tree);
    },
    read(entry) {
      const contents = Buffer.alloc(entry.size);
      if (entry.unpacked || fs.readSync(fd, contents, 0, contents.length, offset + Number(entry.offset)) !== contents.length) {
        throw new Error('Missing packed frontend asset');
      }
      if (entry.integrity && createHash('sha256').update(contents).digest('hex') !== entry.integrity.hash) {
        throw new Error('Frontend asset failed its archive integrity check');
      }
      return contents;
    },
    close() { fs.closeSync(fd); }
  };
}

function fingerprintTree(archive, entry, prefix = '', hash = createHash('sha256')) {
  for (const name of Object.keys(entry.files).sort()) {
    const child = entry.files[name];
    const relative = prefix + name;
    if (child.files) fingerprintTree(archive, child, relative + '/', hash);
    else {
      const data = archive.read(child);
      hash.update(JSON.stringify([relative, data.length]) + '\n');
      hash.update(data);
    }
  }
  return hash;
}

function frontendFingerprint(resources) {
  const archive = openArchive(path.join(resources, 'server.asar'));
  try { return fingerprintTree(archive, archive.lookup('apps/server/dist/client')).digest('hex'); }
  finally { archive.close(); }
}

function resolveProfile(build, supported, fingerprint, fingerprints) {
  if (supported.has(build.t3codeCommitHash)) return build.t3codeCommitHash;
  const profile = fingerprints[fingerprint];
  if (profile && supported.has(profile)) return profile;
  throw Error(`This T3 Code frontend is not compatible (${build.version || build.t3codeCommitHash}). Restore the bundled frontend and check for a router update. The desktop app and MCP server remain available.`);
}

function installationCompatible(config, fingerprint = frontendFingerprint) {
  const appTime = fs.statSync(config.appPath).mtimeMs;
  const serverTime = fs.statSync(config.serverPath).mtimeMs;
  if (appTime === config.appMtime && serverTime === config.serverMtime) return true;
  if (fingerprint(path.dirname(config.appPath)) !== config.frontendFingerprint) return false;
  config.appMtime = appTime;
  config.serverMtime = serverTime;
  return true;
}

module.exports = { openArchive, fingerprintTree, frontendFingerprint, resolveProfile, installationCompatible };
