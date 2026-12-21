// Just enough of React to run one component at a time without a browser: state, refs,
// effects, an outside store and a handle. `host` gives the elements behind refs.
let screen;
const slot = first => screen.slots[screen.at++] ??= first();
const effect = (run, deps) => {
  const own = screen, here = slot(() => ({}));
  if (here.deps && deps?.every((value, i) => Object.is(value, here.deps[i]))) return;
  here.deps = deps;
  own.effects.push(() => { here.stop?.(); here.stop = run(); });
};
const useState = first => {
  const own = screen, here = slot(() => ({ value: first }));
  return [here.value, value => { if (!Object.is(here.value, value)) { here.value = value; own.render(); } }];
};
const React = {
  useState,
  useRef: current => slot(() => ({ current })),
  useEffect: effect,
  useLayoutEffect: effect,
  useImperativeHandle: (ref, make, deps) => effect(() => { ref.current = make(); }, deps),
  useSyncExternalStore(subscribe, read) {
    const own = screen;
    effect(() => subscribe(own.render), [subscribe]);
    return read();
  },
};
const element = (type, props) => ({ type, props });
const runtime = { Fragment: 'fragment', jsx: element, jsxs: element };

// All elements of a tree. With `draw` also those of components inside it that need no state.
function all(node, draw) {
  if (Array.isArray(node)) return node.flatMap(part => all(part, draw));
  if (!node || typeof node !== 'object') return [];
  return [node, ...all(draw && typeof node.type === 'function' ? node.type(node.props) : node.props.children, draw)];
}
function text(node) {
  if (Array.isArray(node)) return node.map(text).filter(Boolean).join(' ');
  if (!node || typeof node !== 'object') return typeof node === 'string' || typeof node === 'number' ? String(node) : '';
  return text(typeof node.type === 'function' ? node.type(node.props) : node.props.children);
}

function mount(component, props, host = () => null) {
  let busy = false, again = false;
  const own = {
    slots: [], at: 0, effects: [], props,
    // State set while drawing, or by an effect, draws once more.
    render() {
      if (busy) { again = true; return; }
      busy = true;
      for (let turn = 0; turn === 0 || again; turn++) {
        if (turn > 20) throw Error('The component never settles');
        again = false;
        screen = own; own.at = 0;
        own.tree = component(own.props);
        screen = null;
        for (const node of all(own.tree)) if (node.props.ref && typeof node.props.ref === 'object') node.props.ref.current = host(node);
        for (const run of own.effects.splice(0)) run();
      }
      busy = false;
    },
    update(changes) { own.props = { ...own.props, ...changes }; own.render(); },
    unmount() { for (const here of own.slots) here.stop?.(); own.tree = null; },
    find: test => all(own.tree, true).filter(typeof test === 'string' ? node => node.props.className?.split(' ').includes(test) : test),
    text: () => text(own.tree),
  };
  own.render();
  return own;
}

module.exports = { React, runtime, mount, text };
