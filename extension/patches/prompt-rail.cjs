// The prompt indicator at the right edge of a chat. Serialized into the
// timeline by thread-ui.cjs, which passes React and the JSX runtime. It takes
// the place of Nightly's own strip, which stays hidden until hovered, and
// keeps the same props and handle. `history` is what T3 has not loaded yet.

// One line of a prompt for the list: the first one with text, without Markdown marks.
function routerPromptLabel(text) {
  // T3 puts "Ultrathink:" on a line of its own before prompts with that effort.
  const start = String(text ?? '').trimStart().replace(/^Ultrathink:\s*/i, '').slice(0, 1500);
  for (const raw of start.split(/\r?\n/)) {
    if (/^\s*(?:`{3,}|~{3,})[^`]*$/.test(raw)) continue;
    const line = raw.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/^\s*(?:(?:#{1,6}|>|[-*+])\s+)+/, '')
      .replace(/(\*{1,3}|~~|`+)(\S(?:.*?\S)?)\1/g, '$2').replace(/\s+/g, ' ').trim();
    if (line) return line.length > 160 ? line.slice(0, 159).trimEnd() + '…' : line;
  }
  return 'Attachment';
}

function RouterPromptRail({ ref, scrollNode, items, history, stripMap, onSelect }, { React, runtime, label }) {
  const { jsx, jsxs } = runtime;
  const [index, setIndex] = React.useState(null);
  const [atEnd, setAtEnd] = React.useState(false);
  const [open, setOpen] = React.useState(false);
  const list = React.useRef(null);
  const loadAll = React.useRef(null);
  const count = items.length;
  const more = Boolean(history?.hasMoreHistory);
  const current = index !== null && index >= 0 && index < count ? index : null;
  const previous = current === null ? null : items[current - 1] ?? null;
  const next = current === null || atEnd ? null : items[current + 1] ?? null;
  React.useImperativeHandle(ref, () => ({
    setCurrentIndex: setIndex,
    setAtEnd,
    step(direction) {
      const target = direction === 'previous' ? previous : next;
      if (target) onSelect(target);
      return target !== null;
    }
  }), [previous, next, onSelect]);
  // "Load earlier prompts" asks for one page after the other until this chat is complete.
  const loadPage = () => {
    if (history.loading) return;
    loadAll.current.pages -= 1;
    history.onLoadEarlier();
  };
  React.useEffect(() => {
    const { chat, pages } = loadAll.current ?? {};
    if (more && pages > 0 && !history.error && chat === history.onLoadEarlier) loadPage();
    else loadAll.current = null;
  }, [history]);
  React.useEffect(() => {
    if (open) list.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' });
  }, [open, current]);
  if (count < (more ? 1 : 2)) return null;

  const step = (name, target, path) => jsx('button', {
    type: 'button', className: 't3-router-step', 'aria-label': name, title: name, disabled: !target,
    onClick: () => target && onSelect(target),
    children: jsx('svg', { viewBox: '0 0 12 12', 'aria-hidden': true, children: jsx('path', { d: path }) })
  });
  const position = current === null ? '–' : current + 1;
  const total = '/' + count + (more ? '+' : '');
  return jsxs('nav', {
    className: 't3-router-prompts', 'aria-label': 'Your prompts in this chat',
    onMouseEnter: () => setOpen(true),
    onMouseLeave: () => setOpen(false),
    onBlur: event => { if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false); },
    onKeyDown: event => {
      if (event.key !== 'Escape' || !open) return;
      event.stopPropagation();
      setOpen(false);
    },
    children: [
      open ? jsx('div', { className: 't3-router-prompt-list', children: jsxs('div', { ref: list, children: [
        jsx('strong', { children: more ? 'Your latest prompts' : 'Your prompts' }),
        more ? jsx('button', {
          type: 'button', className: 't3-router-earlier',
          // The button goes away when all are loaded. Without the focus, that keeps the list open.
          onMouseDown: event => event.preventDefault(),
          onClick: () => { loadAll.current = { chat: history.onLoadEarlier, pages: 50 }; loadPage(); },
          children: history.loading ? 'Loading…' : 'Load earlier prompts'
        }) : null,
        items.map((item, i) => jsxs('button', {
          type: 'button', 'aria-current': i === current ? 'true' : undefined,
          onClick: () => onSelect(item),
          children: [jsx('i', { children: i + 1 }), jsx('span', { dir: 'auto', children: label(item.userText) })]
        }, item.id))
      ] }) }) : null,
      jsxs('div', {
        className: 't3-router-rail',
        // The rail lies beside the scrolling part. Scrolling over it still scrolls the chat.
        onWheel: event => scrollNode?.scrollBy({ top: event.deltaY }),
        children: [
          step('Previous prompt', previous, 'M2.5 7.5 6 4l3.5 3.5'),
          jsxs('button', {
            type: 'button', className: 't3-router-count', 'aria-expanded': open,
            'aria-label': 'Prompt ' + position + ' of ' + (more ? 'the last ' : '') + count + '. Show the list',
            onClick: () => setOpen(true), children: [jsx('b', { children: position }), jsx('span', { 'data-long': total.length > 4, children: total })]
          }),
          jsx('div', { className: 't3-router-ticks', 'aria-hidden': true, children: items.map((item, i) => jsx('button', {
            type: 'button', tabIndex: -1, 'data-current': i === current, 'data-in-view': 'false',
            // The timeline marks the prompts on screen through this map.
            ref: node => {
              if (!node) return;
              stripMap.set(item.id, node);
              return () => { if (stripMap.get(item.id) === node) stripMap.delete(item.id); };
            },
            onClick: () => onSelect(item)
          }, item.id)) }),
          step('Next prompt', next, 'M2.5 4.5 6 8l3.5-3.5')
        ]
      })
    ]
  });
}

module.exports = { routerPromptLabel, RouterPromptRail };
