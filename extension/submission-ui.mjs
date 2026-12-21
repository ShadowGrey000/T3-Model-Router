import { makeSubmissionRouter } from './router-submission-core.mjs';
import { gateway } from './router-gateway.mjs';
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

function promptUser(title, text, label, choices) {
  // Nonmodal so a user can inspect the chat or use another conversation while
  // deciding. This UI only approves a router target or enhanced prompt, never a provider action.
  return new Promise(resolve => {
    const dialog = document.createElement('dialog');
    dialog.className = 't3-router-approval';
    dialog.setAttribute('aria-label', title);
    const heading = document.createElement('strong');
    heading.textContent = title;
    const instructions = document.createElement('p');
    instructions.textContent = text;
    instructions.style.whiteSpace = 'pre-wrap';
    const actions = document.createElement('div');
    const items = Array.isArray(choices) && choices.length
      ? choices
      : [['Cancel', 'cancel'], [label, 'accept']];
    for (const [name, value] of items) {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = name;
      button.addEventListener('click', () => dialog.close(String(value)));
      actions.append(button);
    }
    dialog.append(heading, instructions, actions);
    dialog.addEventListener('close', () => {
      resolve(Array.isArray(choices) && choices.length
        ? (dialog.returnValue || 'cancel')
        : dialog.returnValue === 'accept');
      dialog.remove();
    }, { once: true });
    document.body.append(dialog);
    dialog.show();
  });
}

export const routerPrepare = makeSubmissionRouter({
  request, promptUser,
  report: detail => window.dispatchEvent(new CustomEvent('t3-router-submission', { detail })),
  uuid: () => crypto.randomUUID(),
  now: () => Date.now(),
  delay: ms => new Promise(resolve => setTimeout(resolve, ms)),
});
