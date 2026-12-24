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
  // Large files can be kept beside the archive, in a folder with the same layout.
  const beside = new Map();
  (function collect(entry, folder) {
    for (const [name, child] of Object.entries(entry.files)) {
      if (child.files) collect(child, path.join(folder, name));
      else if (child.unpacked) beside.set(child, path.join(folder, name));
    }
  })(tree, filename + '.unpacked');
  return {
    lookup(name) {
      return name.split('/').reduce((entry, part) => entry.files[part], tree);
    },
    read(entry) {
      const contents = beside.has(entry) ? fs.readFileSync(beside.get(entry)) : Buffer.alloc(entry.size);
      if (contents.length !== entry.size ||
          (!beside.has(entry) && fs.readSync(fd, contents, 0, contents.length, offset + Number(entry.offset)) !== contents.length)) {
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

module.exports = { openArchive, fingerprintTree };
