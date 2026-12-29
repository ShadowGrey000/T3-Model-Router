import { gateway } from './router-gateway.mjs';

// A page that never leaves T3's splash screen after a script error cannot show anything. The
// bridge then takes the changes out and T3 Code opens with its own files.
setTimeout(() => {
  if (!window.__routerErrors || !document.getElementById('boot-shell') || document.getElementById('boot-shell-progress')?.hidden === false) return;
  fetch(`http://127.0.0.1:${gateway.port}/panel`, {
    method: 'POST',
    headers: { authorization: `Bearer ${gateway.token}`, 'content-type': 'application/json' },
    body: JSON.stringify({ action: 'broken', build: gateway.build }),
  }).catch(() => {});
}, 15000);
