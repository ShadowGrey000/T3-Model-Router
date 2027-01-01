// Compact icon-based Router controls beside the paperclip in main chats and side chats.
import { gateway } from './router-gateway.mjs';
import { chatSwitch, setChatSwitch } from './router-chats.mjs';

const ICONS = {
  router: '<svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="18" cy="18" r="2.5"/><path d="M8.5 6h7M6 8.5v3.5a6 6 0 0 0 6 6h3.5"/></svg>',
  account: '<svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M4.5 20a7.5 7.5 0 0 1 15 0"/></svg>',
  mode: '<svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16M4 12h10M4 18h6"/><path d="m17 15 3 3-3 3"/></svg>',
  model: '<svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="7" y="7" width="10" height="10" rx="2"/><path d="M9 3v4M15 3v4M9 17v4M15 17v4M3 9h4M3 15h4M17 9h4M17 15h4"/></svg>',
  effort: '<svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2 4 14h7l-1 8 9-12h-7z"/></svg>',
  settings: '<svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round"><path d="M10 2h4l.7 2.6 1.8 1 2.6-.7 2 3.5-1.9 1.9v3.4l1.9 1.9-2 3.5-2.6-.7-1.8 1L14 22h-4l-.7-2.6-1.8-1-2.6.7-2-3.5 1.9-1.9v-3.4L2.9 8.4l2-3.5 2.6.7 1.8-1Z"/><circle cx="12" cy="12" r="3.5"/></svg>',
  good: '<svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 10v11H3V10zM7 10l4-8a3 3 0 0 1 3 3v4h5.5a2 2 0 0 1 2 2.3l-1.4 8a2 2 0 0 1-2 1.7H7"/></svg>',
  bad: '<svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 14V3h4v11zM17 14l-4 8a3 3 0 0 1-3-3v-4H4.5a2 2 0 0 1-2-2.3l1.4-8a2 2 0 0 1 2-1.7H17"/></svg>',
  cancel: '<svg aria-hidden="true" width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M18 6 6 18M6 6l12 12"/></svg>',
};

const MODES = {
  Prompt: 'Send the original prompt once to one account and model.',
  Auto: 'Route each requested task separately when the prompt contains multiple actions.',
  Mission: 'Use the selected ordered script or workflow.',
};

function node(tag, value, parent) {
  const element = document.createElement(tag);
  if (value) element.textContent = value;
  parent?.append(element);
  return element;
}

function iconBox(svg, parent) {
  const span = node('span', '', parent);
  span.className = 't3-router-icon';
  span.innerHTML = svg;
  return span;
}

// The chat of a message box: a thread ID, or the draft ID of a chat without messages.
function chatOf(root) {
  const sideThread = root.closest('[data-side-chat-pane]')?.getAttribute('data-side-chat-pane');
  const route = location.hash.startsWith('#/') ? location.hash.slice(1).split('?')[0] : location.pathname;
  const thread = decodeURIComponent(sideThread || route.split('/').filter(Boolean).at(-1) || '');
  return { thread, isDraft: !sideThread && route.startsWith('/draft/') };
}

function composerDraft(root) {
  const { thread, isDraft } = chatOf(root);
  const entries = window.__routerDrafts || [];
  // A new chat has a draft route ID, which differs from its future thread ID.
  // Match its store key instead of borrowing the last threadless composer.
  return [...entries].reverse().find(entry => isDraft
    ? entry.key === thread
    : entry.thread === thread);
}

function reviewEnhancement(draft, original, improved) {
  const dialog = node('dialog');
  dialog.className = 't3-router-enhance-dialog';
  node('h2', 'Enhance prompt', dialog);
  const columns = node('div', '', dialog);
  columns.className = 't3-router-enhance-columns';
  for (const [label, value] of [['Original', original], ['Improved', improved]]) {
    const column = node('section', '', columns);
    node('strong', label, column);
    node('pre', value, column);
  }
  const message = node('p', '', dialog);
  message.setAttribute('role', 'alert');
  const actions = node('div', '', dialog);
  actions.className = 't3-router-enhance-actions';
  const keep = node('button', 'Keep original', actions);
  const replace = node('button', 'Replace draft', actions);
  keep.type = replace.type = 'button';
  replace.dataset.primary = 'true';
  keep.addEventListener('click', () => dialog.close());
  replace.addEventListener('click', () => {
    if (draft.read() !== original) {
      message.textContent = 'The draft changed while the prompt was being improved. Review it and try again.';
      replace.disabled = true;
      return;
    }
    try { draft.replace(improved); dialog.close(); }
    catch (error) { message.textContent = error.message || 'Could not replace the draft.'; }
  });
  dialog.addEventListener('close', () => dialog.remove(), { once: true });
  document.body.append(dialog);
  dialog.showModal();
}

function showEnhanceError(message) {
  const dialog = node('dialog');
  dialog.className = 't3-router-enhance-dialog';
  node('h2', 'Could not enhance prompt', dialog);
  node('p', message, dialog);
  const actions = node('div', '', dialog);
  actions.className = 't3-router-enhance-actions';
  const close = node('button', 'Close', actions);
  close.type = 'button';
  close.addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', () => dialog.remove(), { once: true });
  document.body.append(dialog);
  dialog.showModal();
}

// What this T3 Code build has no place for. Without routing, T3 sends messages itself.
const left = id => gateway.missing?.some(feature => feature.id === id);
const unrouted = left('routing')
  ? `Messages are sent without routing. T3 Code ${gateway.version} changed the code that the router connects to. Check for a router update.`
  : undefined;

let snapshot;
let lastError;
let pending = false;
// The newest change of each setting made while another request is running.
const queued = new Map();
const submissions = new Map();
const toolbars = new Set();

function makeToolbar() {
  const root = node('span');
  root.className = 't3-router-tools';
  root.dataset.routerToolbar = 'true';

  const routerSwitch = node('button', '', root);
  routerSwitch.type = 'button';
  routerSwitch.className = 't3-router-switch';
  routerSwitch.setAttribute('role', 'switch');
  routerSwitch.setAttribute('aria-label', 'T3 Model Router for this chat');
  iconBox(ICONS.router, routerSwitch);
  const aiDot = node('span', 'AI', routerSwitch);
  aiDot.className = 't3-router-badge';
  aiDot.hidden = true;
  node('span', '', routerSwitch).className = 't3-router-track';
  routerSwitch.addEventListener('click', event => {
    const byDefault = snapshot?.mode?.autoRoute;
    if (event.shiftKey) {
      if (typeof byDefault === 'boolean') request('autoRoute', { enabled: !byDefault });
      return;
    }
    const { thread } = chatOf(root);
    const next = !(chatSwitch(thread) ?? byDefault ?? true);
    // A chat that matches the default follows it again.
    setChatSwitch(thread, next === byDefault ? undefined : next);
    renderAll();
  });

  const enhance = node('button', '✨', root);
  enhance.type = 'button';
  enhance.className = 't3-router-enhance';
  enhance.title = 'Enhance prompt';
  enhance.setAttribute('aria-label', 'Enhance prompt');
  enhance.hidden = true;
  enhance.addEventListener('click', async () => {
    const draft = composerDraft(root);
    const original = draft?.read();
    if (!draft) {
      showEnhanceError('Could not connect to this chat’s draft. Reload T3 Code and try again.');
      return;
    }
    if (!original?.trim()) {
      showEnhanceError('Enter a prompt in this chat first.');
      return;
    }
    if (!draft.project) {
      showEnhanceError('Select a project for this chat before enhancing its prompt.');
      return;
    }
    enhance.disabled = true;
    enhance.title = 'Improving prompt…';
    try {
      const response = await fetch(`http://127.0.0.1:${gateway.port}/enhance`, {
        method: 'POST',
        headers: { authorization: `Bearer ${gateway.token}`, 'content-type': 'application/json' },
        body: JSON.stringify({ action: 'enhance', workspace: snapshot.workspace, project: draft.project, text: original }),
        signal: AbortSignal.timeout(185000),
      });
      const result = await response.json();
      if (!response.ok || !result.text) throw Error(result.error || 'Prompt enhancement failed');
      reviewEnhancement(draft, original, result.text);
      enhance.title = 'Enhance prompt';
    } catch (error) {
      enhance.title = error.message || 'Prompt enhancement failed';
      showEnhanceError(enhance.title);
    }
    finally { enhance.disabled = false; }
  });

  const submissionStatus = node('span', '', root);
  submissionStatus.className = 't3-router-submission-status';
  submissionStatus.setAttribute('role', 'status');
  submissionStatus.hidden = true;

  let cancelCurrent;
  const cancelBtn = node('button', '', root);
  cancelBtn.type = 'button';
  cancelBtn.className = 't3-router-cancel';
  cancelBtn.title = 'Cancel this routed request';
  cancelBtn.setAttribute('aria-label', 'Cancel this routed request');
  cancelBtn.innerHTML = ICONS.cancel;
  cancelBtn.hidden = true;
  cancelBtn.addEventListener('click', () => cancelCurrent?.());

  // A finished request can be rated. Routing and Insights learn from it.
  let rateCurrent;
  const rateButtons = [[true, ICONS.good, 'Good result'], [false, ICONS.bad, 'Bad result']].map(([good, icon, title]) => {
    const button = node('button', '', root);
    button.type = 'button';
    button.className = 't3-router-rate';
    button.title = title;
    button.setAttribute('aria-label', `${title} of this routed request`);
    button.innerHTML = icon;
    button.hidden = true;
    button.addEventListener('click', () => rateCurrent?.(good));
    return button;
  });

  // Account selector (AI / Custom / specific account)
  const accountWrap = node('label', '', root);
  accountWrap.className = 't3-router-preset t3-router-account';
  iconBox(ICONS.account, accountWrap);
  const accountPicker = node('select', '', accountWrap);
  accountPicker.className = 't3-router-profile';
  accountPicker.disabled = true;
  accountPicker.setAttribute('aria-label', 'Account routing or primary account');
  accountPicker.addEventListener('change', () => {
    if (!snapshot) return;
    const val = accountPicker.value;
    if (val === '__ai__') {
      request('accountRouting', { accountRouting: 'Ai' });
    } else if (val === '__custom__') {
      request('accountRouting', { accountRouting: 'Custom' });
    } else if (val.startsWith('acct:')) {
      const alias = val.slice(5);
      const currentOrder = Array.isArray(snapshot.mode?.order) ? snapshot.mode.order : [];
      const nextOrder = [alias, ...currentOrder.filter(a => a !== alias)];
      request('primaryAccount', { order: nextOrder });
    }
  });

  // Mode selector (Prompt / Auto / Mission)
  const modeWrap = node('label', '', root);
  modeWrap.className = 't3-router-preset t3-router-mode';
  iconBox(ICONS.mode, modeWrap);
  const modePicker = node('select', '', modeWrap);
  modePicker.className = 't3-router-profile';
  modePicker.disabled = true;
  modePicker.setAttribute('aria-label', 'Routing mode for new requests in all projects');
  for (const [mode, description] of Object.entries(MODES)) {
    const option = new Option(mode, mode);
    option.title = description;
    modePicker.add(option);
  }
  modePicker.addEventListener('change', () => {
    if (snapshot) request('routingMode', { routingMode: modePicker.value });
  });

  // Mission profile chooser (only in Mission mode)
  const chooser = node('select', '', root);
  chooser.className = 't3-router-profile';
  chooser.disabled = true;
  chooser.hidden = true;
  chooser.setAttribute('aria-label', 'Mission profile for all projects');
  node('option', 'Default', chooser);
  chooser.addEventListener('change', () => {
    if (snapshot) request('selectProfile', { name: chooser.value, profileRevision: snapshot.profiles.revision });
  });

  // Compact icon-labeled preset pickers (Model & Effort)
  function presetPicker(iconSvg, title, field, list) {
    const label = node('label', '', root);
    label.className = 't3-router-preset';
    iconBox(iconSvg, label);
    const picker = node('select', '', label);
    picker.className = 't3-router-profile';
    picker.disabled = true;
    picker.setAttribute('aria-label', `${title} preset for new requests in all projects`);
    picker.addEventListener('change', () => {
      if (snapshot) request(field, { [field]: picker.value });
    });
    let shown;
    picker.show = mode => {
      const choices = (mode[list] || []).filter(item => field !== 'modelPreset' || item.name !== 'Medium' || mode[field] === 'Medium');
      const key = JSON.stringify(choices);
      if (shown !== key) {
        picker.replaceChildren(...choices.map(({ name, hint }) => {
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
        ? `${title}: ${current.name}. ${current.hint}`
        : 'Run the T3 Model Router installer again to update the router.';
    };
    return picker;
  }

  const modelPicker = presetPicker(ICONS.model, 'Models', 'modelPreset', 'modelPresets');
  const effortPicker = presetPicker(ICONS.effort, 'Effort', 'effortPreset', 'effortPresets');

  const launch = node('button', '', root);
  launch.type = 'button';
  launch.disabled = true;
  launch.title = 'Open T3 Model Router settings';
  launch.setAttribute('aria-label', launch.title);
  launch.className = 't3-router-launch';
  launch.innerHTML = ICONS.settings;
  launch.addEventListener('click', async () => {
    launch.disabled = true;
    try {
      const response = await fetch(`http://127.0.0.1:${gateway.port}/panel`, {
        method: 'POST',
        headers: { authorization: `Bearer ${gateway.token}`, 'content-type': 'application/json' },
        body: JSON.stringify({ action: 'openApp', workspace: snapshot.workspace }),
        signal: AbortSignal.timeout(10000),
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

  const controls = [routerSwitch, accountPicker, modePicker, chooser, modelPicker, effortPicker];
  let accountKey = '';

  const bar = {
    root,
    setBusy(busy) {
      for (const control of controls) control.disabled = busy;
    },
    render() {
      const failed = lastError || unrouted;
      launch.disabled = Boolean(lastError) || !snapshot;
      const { thread: chat } = chatOf(root);
      const own = chatSwitch(chat);
      const byDefault = snapshot?.mode?.autoRoute;
      // Without an answer from the bridge, the switch still turns the router off for this chat.
      const value = own ?? byDefault ?? (lastError ? true : undefined);
      routerSwitch.disabled = !chat || Boolean(unrouted) || typeof value !== 'boolean';
      routerSwitch.setAttribute('aria-checked', String(value === true));
      routerSwitch.dataset.error = failed ? 'true' : 'false';
      const ai = snapshot?.mode?.aiRouting === true;
      aiDot.hidden = Boolean(failed) || !ai;
      routerSwitch.title = unrouted || (lastError
        ? `${lastError} ${value ? 'Click to send from this chat without the router.' : 'This chat does not use the router.'}`
        : routerSwitch.disabled ? 'Connecting to T3 Model Router'
          : `Router ${value ? 'ON' : 'OFF'} in this chat${ai ? ' · AI' : ''}. ` +
            `${own === undefined ? 'It follows the default for all chats' : `The default for all chats is ${byDefault ? 'ON' : 'OFF'}`}. ` +
            'Click to change this chat, Shift+click to change the default.');
      enhance.hidden = Boolean(failed) || left('enhance') || snapshot?.mode?.manualEnhance !== true;

      if (snapshot && !failed) {
        modelPicker.show(snapshot.mode);
        effortPicker.show(snapshot.mode);

        // Populate account picker
        const accounts = Array.isArray(snapshot.accounts?.accounts) ? snapshot.accounts.accounts : [];
        const excluded = new Set(Array.isArray(snapshot.mode?.excludedAccounts) ? snapshot.mode.excludedAccounts : []);
        const order = Array.isArray(snapshot.mode?.order) ? snapshot.mode.order : [];
        const ordered = [
          ...order.map(alias => accounts.find(a => a.alias === alias)).filter(Boolean),
          ...accounts.filter(a => !order.includes(a.alias)),
        ];
        const nextKey = JSON.stringify(ordered.map(a => [a.alias, a.label, excluded.has(a.alias)]));
        if (accountKey !== nextKey) {
          accountPicker.replaceChildren(
            new Option('AI', '__ai__'),
            new Option('Custom', '__custom__'),
            ...ordered.map(a => {
              const name = (a.label || a.alias) + (excluded.has(a.alias) ? ' (off)' : '');
              const opt = new Option(name, 'acct:' + a.alias);
              opt.title = excluded.has(a.alias) ? `${a.label || a.alias} (excluded from routing)` : `Use ${a.label || a.alias} first`;
              return opt;
            }),
          );
          accountKey = nextKey;
        }
        const acctMode = snapshot.mode?.accountRouting;
        if (acctMode === 'Ai') {
          accountPicker.value = '__ai__';
          accountWrap.title = accountPicker.title = 'Account: AI selects best account';
        } else if (acctMode === 'Custom') {
          accountPicker.value = '__custom__';
          accountWrap.title = accountPicker.title = 'Account: Custom order per task class';
        } else if (order[0]) {
          accountPicker.value = 'acct:' + order[0];
          const first = ordered.find(a => a.alias === order[0]);
          accountWrap.title = accountPicker.title = `Primary account: ${first?.label || order[0]}`;
        }
        accountPicker.disabled = false;

        const mode = snapshot.mode.routingMode;
        modePicker.value = mode || 'Mission';
        modeWrap.title = modePicker.title = `Mode: ${mode || 'Mission'} · ${MODES[mode] || ''}`;
        modePicker.disabled = !MODES[mode];

        const profiles = snapshot.profiles;
        chooser.hidden = modePicker.value !== 'Mission';
        if (profiles) {
          const pKey = JSON.stringify(profiles.names);
          if (chooser.dataset.names !== pKey) {
            chooser.replaceChildren(...profiles.names.map(name => new Option(name, name)));
            chooser.dataset.names = pKey;
          }
          chooser.value = profiles.active;
          chooser.title = `${profiles.active} · Mission workflow`;
          chooser.disabled = false;
        }
      } else if (failed) {
        for (const control of controls.slice(1)) {
          control.disabled = true;
          control.title = failed;
        }
      }

      // Update submission status scoped to this pane (side-chat or main thread)
      const sidePane = root.closest('[data-side-chat-pane]');
      const sideThread = sidePane?.getAttribute('data-side-chat-pane');
      const path = location.pathname;
      const route = location.hash.startsWith('#/') ? location.hash.slice(1).split('?')[0] : path;
      const thread = sideThread || route.split('/').filter(Boolean).at(-1);
      const current = [...submissions.values()].findLast(({ detail, expires }) =>
        expires > Date.now() && (
          sideThread
            ? (detail.thread === sideThread || encodeURIComponent(detail.thread) === sideThread)
            : ((detail.path === path && route === path) || encodeURIComponent(detail.thread) === thread || detail.thread === thread)
        ));
      submissionStatus.hidden = !current;
      if (current && submissionStatus.textContent !== current.detail.text) {
        submissionStatus.textContent = current.detail.text;
        submissionStatus.title = current.detail.text;
      }
      cancelCurrent = current?.detail.cancel;
      cancelBtn.hidden = !cancelCurrent;
      rateCurrent = current?.rate;
      for (const button of rateButtons) button.hidden = !rateCurrent;
    },
  };

  toolbars.add(bar);
  bar.render();
  return bar;
}

function renderAll() {
  for (const bar of [...toolbars]) {
    if (!bar.root.isConnected) {
      toolbars.delete(bar);
      continue;
    }
    bar.render();
  }
}

window.addEventListener('t3-router-submission', ({ detail }) => {
  // There is time to read a result before rating it.
  const shown = detail.rate ? 180000 : 12000;
  const entry = { detail, expires: detail.cancel ? Infinity : Date.now() + shown };
  if (detail.rate) entry.rate = async good => {
    entry.rate = undefined;
    const say = text => window.dispatchEvent(new CustomEvent('t3-router-submission', { detail: { ...detail, rate: undefined, text } }));
    renderAll();
    try { await detail.rate(good); } catch (error) {
      if (submissions.get(detail.key) === entry) say(error.message || 'The rating was not saved');
      return;
    }
    if (submissions.get(detail.key) === entry) say(good ? 'Rated as good' : 'Rated as bad');
  };
  submissions.set(detail.key, entry);
  if (!detail.cancel) {
    setTimeout(() => {
      if (submissions.get(detail.key) === entry) submissions.delete(detail.key);
      renderAll();
    }, shown);
  }
  renderAll();
});

// Mount a compact synchronized toolbar into EVERY visible composer footer (main chat + side chats).
function mountSwitches() {
  const anchors = [...document.querySelectorAll('[data-chat-composer-footer] > :first-child:not([data-chat-composer-actions]) > button')]
    .filter(el => !el.closest('[inert]') && el.getBoundingClientRect().width > 0);
  for (const attach of anchors) {
    const existing = attach.parentElement?.querySelector(':scope > .t3-router-tools');
    if (existing) {
      if (attach.nextElementSibling !== existing) attach.after(existing);
      continue;
    }
    const bar = makeToolbar();
    attach.after(bar.root);
  }
  renderAll();
}

async function request(action = 'status', args = {}) {
  const write = action !== 'status';
  if (pending) {
    if (write) {
      for (const bar of toolbars) bar.setBusy(true);
      queued.delete(action);
      queued.set(action, args);
    }
    return;
  }
  pending = true;
  if (write) for (const bar of toolbars) bar.setBusy(true);
  lastError = undefined;
  try {
    const response = await fetch(`http://127.0.0.1:${gateway.port}/panel`, {
      method: 'POST',
      headers: { authorization: `Bearer ${gateway.token}`, 'content-type': 'application/json' },
      body: JSON.stringify({ action, panelProject: '', workspace: snapshot?.workspace, revision: snapshot?.revision, ...args }),
      signal: AbortSignal.timeout(10000),
    });
    const data = await response.json();
    // Another window is using the bridge. The next check reads the settings.
    if (response.status !== 409 || write) {
      if (!response.ok) throw new Error(data.error);
      if (typeof data.mode?.autoRoute !== 'boolean') throw new Error('Router mode unavailable');
      snapshot = data.profiles ? data : { ...snapshot, mode: data.mode };
    }
  } catch (error) {
    lastError = error.message || 'Router unavailable';
  } finally {
    pending = false;
  }
  renderAll();
  const [next] = queued;
  if (lastError) queued.clear();
  else if (next) {
    queued.delete(next[0]);
    request(...next);
  }
}

function refresh() {
  if (document.hidden) return;
  mountSwitches();
  hideInternalThreads();
  if ([...toolbars].some(b => b.root.isConnected)) request();
}

function hideInternalThreads() {
  for (const link of document.querySelectorAll('a[href], button, [role="button"]')) {
    const label = link.getAttribute('aria-label') || link.textContent.trim();
    const internal = /^Router internal: (?:Prompt enhancer|Prompt planning)/.test(label);
    // T3 can reuse a hidden row for another chat, so show it again.
    if (internal !== (link.dataset.routerInternal === 'true')) {
      if (internal) link.dataset.routerInternal = 'true';
      else delete link.dataset.routerInternal;
    }
  }
}

// A reply streams in as many small changes. Add missing controls at once, and
// leave the full pass, which looks at every link, for a few times a second.
const missingControls = () => [...toolbars].some(bar => !bar.root.isConnected) ||
  Boolean(document.querySelector('[data-chat-composer-footer] > :first-child:not([data-chat-composer-actions]):has(> button):not(:has(> .t3-router-tools))'));
let frame;
let pass;
new MutationObserver(() => {
  frame ||= requestAnimationFrame(() => { frame = 0; if (missingControls()) mountSwitches(); });
  pass ||= setTimeout(() => { pass = 0; mountSwitches(); hideInternalThreads(); }, 250);
}).observe(document.body, { childList: true, characterData: true, subtree: true });
setInterval(refresh, 3000);
document.addEventListener('visibilitychange', refresh);
refresh();
