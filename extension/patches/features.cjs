const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const { patchPicker } = require('./account-limit.cjs');
const { patchRouting, patchDraft } = require('./submission.cjs');
const ui = require('./thread-ui.cjs');

// What the extension adds to T3 Code's own files. A feature that does not fit a build is left
// out and the rest stays. `needs` names a feature whose code this one uses.
const features = [
  { id: 'limits', label: 'limits in the model picker', run: patchPicker },
  { id: 'rail', label: 'prompt navigation', run: ui.patchPromptRail },
  { id: 'running', label: 'account, model and effort of a chat', run: ui.patchRunning },
  { id: 'row', label: 'account and model beside Working', run: ui.patchWorkingRow, needs: 'running' },
  { id: 'details', label: 'hiding the chat card beside open Thread Details', run: ui.patchDetailsOpen, needs: 'running' },
  { id: 'line', label: 'account, model and effort in the message box', run: ui.patchComposerLine, needs: 'running' },
  { id: 'pick', label: 'unsent model choice', run: ui.patchPick, needs: 'running' },
  { id: 'background', label: 'account and model of a background task', run: ui.patchBackgroundTask, needs: 'running' },
  { id: 'usage', label: 'limit bars in Thread Details', run: ui.patchUsageBars },
  { id: 'routing', label: 'routing messages before they are sent', run: patchRouting },
  { id: 'enhance', label: 'Enhance prompt button', run: patchDraft },
];

function validScript(file) {
  const module = file + '.check.mjs';
  fs.copyFileSync(file, module);
  try { return spawnSync(process.execPath, ['--check', module], { windowsHide: true }).status === 0; }
  finally { fs.rmSync(module); }
}

/**
 * Adds every feature that fits to a copy of the interface and returns the others with the reason.
 * Each one is added completely or not at all.
 */
function applyFeatures(frontend, { list = features, valid = validScript } = {}) {
  const assets = path.join(frontend, 'assets');
  const files = fs.readdirSync(assets).map(name => path.join(assets, name));
  const read = () => new Map(files.map(file => [file, fs.readFileSync(file)]));
  const write = contents => { for (const [file, data] of contents) fs.writeFileSync(file, data); };
  const original = read();
  function attempt(checkEach) {
    const missing = [];
    for (const { id, label, run, needs } of list) {
      const before = read();
      try {
        if (missing.some(other => other.id === needs)) throw Error(`It needs: ${list.find(other => other.id === needs).label}`);
        run(frontend);
        if (checkEach && !files.every(file => before.get(file).equals(fs.readFileSync(file)) || valid(file))) {
          throw Error('Unsupported T3 Code interface: the result is not valid');
        }
      } catch (error) {
        write(before);
        missing.push({ id, label, reason: error.message });
      }
    }
    return missing;
  }
  const missing = attempt(false);
  if (files.every(file => original.get(file).equals(fs.readFileSync(file)) || valid(file))) return missing;
  // Rare, and slower: find out which one breaks the result.
  write(original);
  return attempt(true);
}

module.exports = { features, applyFeatures };
