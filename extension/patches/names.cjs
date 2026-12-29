const fs = require('node:fs');
const path = require('node:path');

// T3's build gives most variables a new short name each time its interface changes. Property
// names and texts stay. A patch describes the code around the place it changes, and this finds
// the names in it, so one patch fits every build that has the same code.
//
// In a pattern:
//   «name»   a variable. The same name stands for the same variable in the whole file.
//   «_name»  a variable that only this pattern knows.
//   «#»      a number, such as a cache slot.
//   «~»      text up to the next quote or backtick, such as a translation hash or more CSS classes.
//   «*»      other properties of the same object, without nested ones.
//   «...»    a short stretch of any code.
//
// A place that is missing, or fits more than once, stops the installation. So does a variable
// that two patterns disagree about. Nothing is guessed.

// Text that only one file of the interface has. T3's build can move code to a file with
// another name, so this decides, and the usual name helps when the text is gone.
const marks = {
  ChatView: 'group/details-items',
  ProviderModelPicker: '.entry.accentColor',
  ReadOnlyThreadTimeline: 'hasPersistentGutter:',
  ownerWindow: '`EnvironmentCommands.dispatchMessage`',
};
/** The file names that hold this part of the interface. `read` returns the text of a file. */
function locate(names, read, prefix) {
  const scripts = names.filter(name => name.endsWith('.js'));
  const marked = marks[prefix] ? scripts.filter(name => read(name).includes(marks[prefix])) : [];
  return marked.length === 1 ? marked : scripts.filter(name => name.startsWith(prefix + '-'));
}

function openAsset(frontend, prefix) {
  const assets = path.join(frontend, 'assets');
  const files = locate(fs.readdirSync(assets), name => fs.readFileSync(path.join(assets, name), 'utf8'), prefix);
  if (files.length !== 1) throw Error(`Unsupported T3 Code interface: expected one ${prefix}, found ${files.length}`);
  const file = path.join(assets, files[0]);
  // Later features must not discover their React or JSX names in earlier helpers.
  const marker = '\n/* T3 Model Router helpers */\n';
  const [original, ...helpers] = fs.readFileSync(file, 'utf8').split(marker);
  let source = original;
  const names = {};
  const fail = (problem, place) => { throw Error(`Unsupported T3 Code interface: ${prefix} ${problem} ${place}`); };

  function learn(found, place) {
    for (const [name, value] of Object.entries(found)) {
      if (name.startsWith('_')) continue;
      if (names[name] !== undefined && names[name] !== value) fail(`has two variables for ${name} at`, place);
      names[name] = value;
    }
  }
  function compile(pattern) {
    const groups = [];
    const text = value => value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const parts = pattern.split(/«([^»]+)»/).map((part, i) => {
      if (i % 2 === 0) return text(part);
      if (part === '#') return '\\d+';
      if (part === '~') return '[^`"]*';
      if (part === '*') return '[^{}]{0,300}?';
      if (part === '...') return '[^]{0,200}?';
      if (names[part] !== undefined) return `(?<![\\w$])${text(names[part])}(?![\\w$])`;
      const seen = groups.indexOf(part);
      if (seen >= 0) return `\\${seen + 1}(?![\\w$])`;
      groups.push(part);
      return '(?<![\\w$])([A-Za-z_$][\\w$]*)(?![\\w$])';
    });
    return { groups, expression: new RegExp(parts.join(''), 'g') };
  }
  // Bundlers emit imported helpers as either (0,ns.method)(...) or ns.method(...).
  // Match both spellings without rewriting the bundle or relaxing uniqueness.
  function matches(pattern) {
    const direct = pattern.replace(/\(0,(«\w+»\.\w+)\)\(/g, '$1(');
    const { groups, expression } = compile(pattern);
    const places = [...source.matchAll(expression)];
    if (direct !== pattern) places.push(...source.matchAll(compile(direct).expression));
    return { groups, places };
  }
  /** Finds one place, learns its names and returns its exact text. With `repeated`, several equal places are fine. */
  function find(pattern, { repeated = false } = {}) {
    const { groups, places } = matches(pattern);
    if (!places.length) fail('has no', pattern);
    if (places.length > 1 && !repeated) fail(`has ${places.length} places for`, pattern);
    for (const place of places) learn(Object.fromEntries(groups.map((name, i) => [name, place[i + 1]])), pattern);
    return places[0][0];
  }
  /** Learns variables from the one `{property:variable,…}=` that has all these properties. */
  function unpack(properties) {
    const wanted = Object.entries(properties);
    const fits = [];
    for (const [, body] of source.matchAll(/\{([^{}]*)\}=/g)) {
      if (!wanted.every(([property]) => body.includes(property))) continue;
      const variables = new Map(body.split(',').map(item => item.split('=')[0].split(':')).map(([key, value = key]) => [key, value]));
      if (wanted.every(([property]) => /^[A-Za-z_$][\w$]*$/.test(variables.get(property) ?? ''))) fits.push(variables);
    }
    const place = wanted.map(([property]) => property).join(', ');
    if (fits.length !== 1) fail(`has ${fits.length} places that unpack`, place);
    learn(Object.fromEntries(wanted.map(([property, name]) => [name, fits[0].get(property)])), place);
  }
  /** Whether a place exists, without learning from it. */
  const has = pattern => matches(pattern).places.length > 0;
  /**
   * Continues in the async function that holds this place. Some builds keep it inside its component.
   * Others move it out, and it gets what it uses as arguments, under other names. The variables
   * known so far then take their names in there, and `added` are passed along.
   */
  function enter(pattern, added) {
    const place = find(pattern);
    const before = source.slice(0, source.indexOf(place));
    const [start, moved, parameters] = [...before.matchAll(/function ([\w$]+)\(([\w$,]+)\)\{return async\([\w$,]*\)=>\{/g)].at(-1) ?? [];
    if (!start || /[;}]function /.test(before.slice(before.lastIndexOf(start) + start.length))) return;
    const calls = [...source.matchAll(new RegExp(`(?<![\\w$.])(?<!function )${moved.replaceAll('$', '\\$')}\\(([\\w$,]*)\\)`, 'g'))];
    const inside = parameters.split(',');
    const outside = calls[0]?.[1].split(',');
    if (calls.length !== 1 || outside.length !== inside.length) fail('does not pass its variables once to', pattern);
    for (const [name, value] of Object.entries(names)) {
      const at = outside.indexOf(value);
      if (at < 0) delete names[name];
      else names[name] = inside[at];
    }
    const [call] = calls[0];
    replace(call, `${call.slice(0, -1)},${added})`);
    replace(start, start.replace(`(${parameters})`, () => `(${parameters},${added})`));
  }
  /** The name under which this file exports a variable. */
  function exported(variable) {
    const all = [...source.matchAll(/export\s*\{([^}]*)\}/g)].flatMap(([, list]) => list.split(',')).map(item => item.trim().split(' as '));
    const matches = all.filter(([name]) => name === variable);
    if (matches.length !== 1) fail('does not export', variable);
    return matches[0].at(-1);
  }
  /** Replaces text that `find` returned. */
  function replace(place, replacement) {
    if (source.split(place).length !== 2) fail('does not have exactly one', place);
    source = source.replace(place, () => replacement);
  }
  return {
    // Using a name that no pattern found is a mistake in the patch, never text for T3's code.
    names: new Proxy(names, { get: (all, name) => all[name] ?? fail('has no variable found for', String(name)) }),
    file, find, has, enter, unpack, exported, replace,
    append(code) { helpers.push(code); },
    prepend(code) { source = code + source; },
    save() { fs.writeFileSync(file, [source, ...helpers].join(marker)); },
  };
}

module.exports = { openAsset, locate, marks };
