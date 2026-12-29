// The Router switch of a single chat. A chat without an entry follows the default for all chats.
// The page keeps this, so a chat can be turned off even while the bridge is stopped.
const name = 't3-router-chats';
let kept = {};

function read() {
  try {
    const saved = JSON.parse(localStorage.getItem(name));
    if (saved && typeof saved === 'object' && !Array.isArray(saved)) return saved;
  } catch { /* Without storage the choices last until the page reloads. */ }
  return kept;
}

/** The choice for the first of these chat IDs that has one, or undefined. */
export function chatSwitch(...ids) {
  const saved = read();
  return ids.filter(Boolean).map(id => saved[id]).find(value => typeof value === 'boolean');
}

/** Saves a choice for one chat. Without a value the chat follows the default again. */
export function setChatSwitch(id, value) {
  if (!id) return;
  const { [id]: _previous, ...rest } = read();
  if (typeof value === 'boolean') rest[id] = value;
  kept = Object.fromEntries(Object.entries(rest).slice(-1000));
  try { localStorage.setItem(name, JSON.stringify(kept)); } catch { /* See read. */ }
}
