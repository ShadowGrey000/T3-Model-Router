// Router controls beside the paperclip. The installer prepends the bridge address.
function node(tag, value, parent) {
  const element = document.createElement(tag);
  if (value) element.textContent = value;
  parent?.append(element);
  return element;
}

function button(parent, title, action) {
  const control = node('button', title, parent);
  control.type = 'button';
  control.addEventListener('click', action);
  return control;
}

let snapshot;
let pending = false;
let queued;
const routerSwitch = button(null, '', () => {
  if (snapshot) request('autoRoute', {enabled: !snapshot.mode.autoRoute});
});
routerSwitch.className = 't3-router-switch';
routerSwitch.setAttribute('role', 'switch');
routerSwitch.setAttribute('aria-label', 'Automatic T3 Model Router for all projects');
const switchLabel = node('span', 'Router', routerSwitch);
node('span', '', routerSwitch).className = 't3-router-track';
function showMode(value, error) {
  routerSwitch.disabled = typeof value !== 'boolean';
  routerSwitch.setAttribute('aria-checked', String(value === true));
  const ai = snapshot?.mode?.aiRouting === true;
  switchLabel.textContent = error ? 'Router !' : ai ? 'Router · AI' : 'Router';
  routerSwitch.title = error || (routerSwitch.disabled ? 'Connecting to T3 Model Router' :
    `Automatic routing ${value ? 'on' : 'off'} for new tasks in all projects. ${ai ? 'Chat AI chooses accounts and models.' : 'Local rules choose accounts and models.'} Change this in the desktop app.`);
}
showMode();

const chatTools = node('span');
chatTools.className = 't3-router-tools';
chatTools.append(routerSwitch);
const modePicker = node('select', '', chatTools);
modePicker.className = 't3-router-profile';
modePicker.disabled = true;
modePicker.setAttribute('aria-label', 'Routing mode for new requests in all projects');
const modes = {
  Prompt: 'Send the original prompt once to one account and model.',
  Auto: 'Route each requested task separately when the prompt contains multiple actions.',
  Mission: 'Use the selected ordered script or workflow.'
};
for (const [mode, description] of Object.entries(modes)) {
  const option = new Option(mode, mode);
  option.title = description;
  modePicker.add(option);
}
modePicker.addEventListener('change', () => {
  if (snapshot) request('routingMode', {routingMode: modePicker.value});
});
const chooser = node('select', '', chatTools);
chooser.className = 't3-router-profile';
chooser.disabled = true;
chooser.setAttribute('aria-label', 'Mission profile for all projects');
node('option', 'Default', chooser);
chooser.addEventListener('change', () => {
  if (snapshot) request('selectProfile', {name: chooser.value, profileRevision: snapshot.profiles.revision});
});

/** A preset picker. `field` names the current value in the router mode, `list` its choices. */
function presetPicker(title, field, list) {
  const label = node('label', '', chatTools);
  label.className = 't3-router-preset';
  node('span', title, label);
  const picker = node('select', '', label);
  picker.className = 't3-router-profile';
  picker.disabled = true;
  picker.setAttribute('aria-label', `${title} preset for new requests in all projects`);
  picker.addEventListener('change', () => {
    if (snapshot) request(field, {[field]: picker.value});
  });
  let shown;
  picker.show = mode => {
    // Medium only ever changed effort, which has its own preset now.
    const choices = (mode[list] || []).filter(item => field !== 'modelPreset' || item.name !== 'Medium' || mode[field] === 'Medium');
    const key = JSON.stringify(choices);
    if (shown !== key) {
      picker.replaceChildren(...choices.map(({name, hint}) => {
        const option = new Option(name, name);
        option.title = hint;
        return option;
      }));
      shown = key;
    }
    const current = choices.find(item => item.name === mode[field]);
    picker.value = current?.name || '';
    picker.disabled = !current;
    label.title = picker.title = current
      ? `${title} preset · ${current.name}. ${current.hint} Applies to new requests in all projects.`
      : 'Run the T3 Model Router installer again to update the router.';
  };
  return picker;
}
const presets = [
  presetPicker('Models', 'modelPreset', 'modelPresets'),
  presetPicker('Effort', 'effortPreset', 'effortPresets')
];
const controls = [routerSwitch, modePicker, chooser, ...presets];

function displayProfiles(profiles) {
  for (const picker of presets) picker.show(snapshot.mode);
  const mode = snapshot.mode.routingMode;
  modePicker.value = mode || 'Mission';
  modePicker.title = modes[mode] || 'Update RouterCli to switch modes.';
  modePicker.disabled = !modes[mode];
  chooser.hidden = modePicker.value !== 'Mission';
  const key = JSON.stringify(profiles.names);
  if (chooser.dataset.names !== key) {
    chooser.replaceChildren(...profiles.names.map(name => new Option(name, name)));
    chooser.dataset.names = key;
  }
  chooser.value = profiles.active;
  chooser.title = profiles.active + ' · Script or workflow for new missions. Edit in the desktop app.';
  chooser.disabled = false;
}
const launch = button(chatTools, '', async () => {
  launch.disabled = true;
  try {
    const response = await fetch(`http://127.0.0.1:${gateway.port}/panel`, {
      method: 'POST',
      headers: { authorization: `Bearer ${gateway.token}`, 'content-type': 'application/json' },
      body: JSON.stringify({action: 'openApp', workspace: snapshot.workspace}),
      signal: AbortSignal.timeout(10000)
    });
    const data = await response.json();
    if (!data.opened) throw Error(data.error || 'Unable to open the router app');
    launch.title = 'Open T3 Model Router settings';
    launch.removeAttribute('data-error');
  } catch (error) {
    launch.title = error.message;
    launch.dataset.error = 'true';
  } finally {
    launch.disabled = false;
  }
});
launch.disabled = true;
launch.title = 'Open T3 Model Router settings';
launch.setAttribute('aria-label', launch.title);
launch.className = 't3-router-launch';
launch.innerHTML = '<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M10 2h4l.7 2.6 1.8 1 2.6-.7 2 3.5-1.9 1.9v3.4l1.9 1.9-2 3.5-2.6-.7-1.8 1L14 22h-4l-.7-2.6-1.8-1-2.6.7-2-3.5 1.9-1.9v-3.4L2.9 8.4l2-3.5 2.6.7 1.8-1Z"/><circle cx="12" cy="12" r="3.5"/></svg>';

// Find the paperclip by its place, first in the footer of the message box. Its name
// changes with what it can add, such as a folder or a secret, and is translated.
function mountSwitch() {
  const attach = [...document.querySelectorAll('[data-chat-composer-footer] > :first-child:not([data-chat-composer-actions]) > button')]
    .find(el => !el.closest('[inert]') && el.getBoundingClientRect().width);
  if (attach && attach.nextElementSibling !== chatTools) attach.after(chatTools);
}


async function request(action = 'status', args = {}) {
  const write = action !== 'status';
  if (pending) {
    // A status poll is running. Send the change as soon as it finishes.
    if (write) {
      for (const control of controls) control.disabled = true;
      queued = {action, args};
    }
    return;
  }
  pending = true;
  if (write) for (const control of controls) control.disabled = true;
  let failed;
  try {
    const response = await fetch(`http://127.0.0.1:${gateway.port}/panel`, {
      method: 'POST',
      headers: { authorization: `Bearer ${gateway.token}`, 'content-type': 'application/json' },
      body: JSON.stringify({ action, panelProject: '', workspace: snapshot?.workspace, revision: snapshot?.revision, ...args }),
      signal: AbortSignal.timeout(10000)
    });
    const data = await response.json();
    // Another window is using the bridge. Keep the last state until the next poll.
    if (response.status === 409 && !write) return;
    if (!response.ok) throw new Error(data.error);
    if (typeof data.mode?.autoRoute !== 'boolean') throw new Error('Router mode unavailable');
    // A mode change returns only the mode. Other answers are complete.
    snapshot = data.profiles ? data : {...snapshot, mode: data.mode};
    launch.disabled = false;
  } catch (error) {
    failed = error.message || 'Router unavailable';
  } finally {
    pending = false;
  }
  if (snapshot) displayProfiles(snapshot.profiles);
  if (failed) {
    for (const control of controls) control.disabled = true;
    for (const control of controls.slice(1)) control.title = failed;
  }
  showMode(failed ? undefined : snapshot?.mode.autoRoute, failed);
  const next = queued;
  queued = undefined;
  if (next && !failed) request(next.action, next.args);
}

function refresh() {
  // Each poll starts the router CLI, so skip it while nobody can see the result.
  if (document.hidden) return;
  mountSwitch();
  if (routerSwitch.isConnected) request();
}

let frame;
new MutationObserver(() => {
  if (frame || routerSwitch.isConnected) return;
  frame = requestAnimationFrame(() => { frame = 0; mountSwitch(); });
}).observe(document.body, {childList: true, subtree: true});
setInterval(refresh, 3000);
document.addEventListener('visibilitychange', refresh);
refresh();
