import { makeSubmissionRouter } from './router-submission-core.mjs';
import { gateway } from './router-gateway.mjs';
import { chatSwitch, setChatSwitch } from './router-chats.mjs';
export { requestedRouter } from './router-submission-core.mjs';

async function request(payload) {
  const response = await fetch(`http://127.0.0.1:${gateway.port}/submission`, {
    method: 'POST',
    headers: { authorization: `Bearer ${gateway.token}`, 'content-type': 'application/json' },
    body: JSON.stringify(payload),
    signal: AbortSignal.timeout(32_000),
  }).catch(() => { throw Error('Router bridge unavailable. Restart the bridge or restore the bundled frontend.'); });
  const data = await response.json();
  if (!response.ok) throw Error(data.error || 'Router submission failed');
  return data;
}

// Requests from several chats can wait at once, so their questions stack.
function approvalStack() {
  let stack = document.querySelector('.t3-router-approvals');
  if (!stack) {
    stack = document.createElement('div');
    stack.className = 't3-router-approvals';
    document.body.append(stack);
  }
  return stack;
}

function promptUser(title, text, label, choices) {
  // Nonmodal so a user can inspect the chat or use another conversation while
  // deciding. This UI only approves a router target or enhanced prompt, never a provider action.
  return new Promise(resolve => {
    const dialog = document.createElement('dialog');
    dialog.className = 't3-router-approval';
    dialog.setAttribute('aria-label', title);
    // It takes the focus itself, so a key meant for the message box presses no button.
    dialog.tabIndex = -1;
    const heading = document.createElement('strong');
    heading.textContent = title;
    const instructions = document.createElement('p');
    instructions.textContent = text;
    const actions = document.createElement('div');
    const items = Array.isArray(choices) && choices.length
      ? choices
      : [['Cancel', 'cancel'], [label, 'accept']];
    const primary = items.at(-1)[1];
    for (const [name, value] of items) {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = name;
      if (value === primary) button.dataset.primary = 'true';
      button.addEventListener('click', () => dialog.close(String(value)));
      actions.append(button);
    }
    dialog.append(heading, instructions, actions);
    // A dialog that leaves the page usable does not close on Escape by itself.
    dialog.addEventListener('keydown', event => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      dialog.close('cancel');
    });
    dialog.addEventListener('close', () => {
      resolve(Array.isArray(choices) && choices.length
        ? (dialog.returnValue || 'cancel')
        : dialog.returnValue === 'accept');
      const stack = dialog.parentElement;
      dialog.remove();
      if (!stack?.childElementCount) stack?.remove();
    }, { once: true });
    approvalStack().append(dialog);
    dialog.show();
    dialog.focus();
  });
}

const prepare = makeSubmissionRouter({
  request, promptUser,
  report: detail => window.dispatchEvent(new CustomEvent('t3-router-submission', { detail })),
  uuid: () => crypto.randomUUID(),
  now: () => Date.now(),
  delay: ms => new Promise(resolve => setTimeout(resolve, ms)),
});

export function routerPrepare(input) {
  const enabled = chatSwitch(input.draft, input.thread);
  // A new chat gets its lasting ID with the first message.
  if (enabled !== undefined) setChatSwitch(input.thread, enabled);
  return prepare({ ...input, enabled });
}
