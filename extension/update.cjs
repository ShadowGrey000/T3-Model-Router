const fs = require('node:fs');
const path = require('node:path');

/** Identifies the installed T3 Code without reading it, or null while an update replaces it. */
function installStamp(resources) {
  try {
    return ['app.asar', 'server.asar'].map(name => {
      const { size, mtimeMs } = fs.statSync(path.join(resources, name));
      return size + ':' + mtimeMs;
    }).join(' ');
  } catch { return null; }
}

/**
 * Returns a check to run every few seconds. After T3 Code changed, it calls `rebuild` once two
 * checks in a row saw the same files, so an update that is still copying is left alone.
 * `giveUp` runs when the same T3 Code could not be read or rebuilt several times.
 */
function watchInstall({ stamp, built, rebuild, giveUp, attempts = 5 }) {
  let seen, hopeless, failed = 0, busy = false;
  return async function check() {
    if (busy) return;
    const now = stamp();
    if (now === null || now !== seen) {
      seen = now;
      failed = 0;
      return;
    }
    if (now === built() || now === hopeless) return;
    busy = true;
    try { await rebuild(); }
    catch (error) {
      if (++failed >= attempts) {
        hopeless = now;
        await giveUp(error);
      }
    } finally { busy = false; }
  };
}

module.exports = { installStamp, watchInstall };
