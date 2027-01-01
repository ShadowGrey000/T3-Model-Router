const test = require('node:test');
const assert = require('node:assert/strict');
const { places, movedPlaces, patched } = require('./t3-code.cjs');
const { openAsset } = require('../patches/names.cjs');
const { features } = require('../patches/features.cjs');

const everything = root => { for (const { run } of features) run(root); };
const search = (code, run) => patched(root => run(openAsset(root, 'File')), { files: { File: [code] } });

for (const environment of [false, true]) test(`direct React calls, comma-separated caches and an inline regroup callback${environment ? ', with the environment of the chat' : ''}`, () => {
  const files = Object.fromEntries(Object.entries(movedPlaces).map(([name, code]) => [name,
    code.map(place => place.replace(/\(0,(«\w+»\.\w+)\)\(/g, '$1(')
      .replace(';let «button»;', ',')
      .replace('let «strip»;', ',')
      .replace('t[478]!==', 't[4777]!==«regroup»||t[478]!==')
      .replace('t[472]!==«list»', environment ? 't[4711]!==«environmentId»||t[472]!==«list»' : '$&')
      .replace('{ref:«r4»,', environment ? '$&environmentId:«environmentId»,' : '$&')
      .replace('null,t[472]=', environment ? 'null,t[4711]=«environmentId»,t[472]=' : '$&')
      .replace('onSelect:«jump»(«leave»,«list»)', 'onMarksRegroup:«regroup»,onSelect:function(e,t){return n=>{e(),t.current?.scrollToIndex({index:n.rowIndex,animated:!window.matchMedia(`(prefers-reduced-motion: reduce)`).matches,viewOffset:24})}}(«leave»,«list»)'))
      .filter(place => !place.startsWith('function «jump»')),
  ]));
  const result = patched(everything, { files });
  assert.match(result.ChatView, /jsx\.jsx\(RouterUsage,/);
  assert.match(result.ChatView, /route\.send\(sendIn,command\)/);
  assert.match(result.ProviderModelPicker, /icon=t\[36\];\s+const overallLimit/);
  assert.match(result.ReadOnlyThreadTimeline, /RouterPrompts,\{.*history:history,.*onMarksRegroup:regroup,.*scrollToKey\(\{key:n.id/);
  assert.equal(result.ReadOnlyThreadTimeline.includes('environmentId:environmentId,scrollNode:'), environment);
});

test('direct and indirect calls count toward the same uniqueness check', () => {
  search('R.useRef(a);(0,R.useRef)(a)', file => {
    assert.throws(() => file.find('(0,«react».useRef)(«_v»)'), /2 places/);
  });
});

for (const [layout, files] of Object.entries({ 'functions inside': places, 'functions moved out': movedPlaces })) test(`a build that only renames variables gets the same patches: ${layout}`, () => {
  // The real names are short and use $, which is special in replacements and expressions.
  const names = new Map();
  const rename = name => names.get(name) ?? names.set(name, '$' + names.size.toString(36) + '$').get(name);
  const plain = patched(everything, { files }), renamed = patched(everything, { files, rename });
  const original = new Map([...names].map(([name, short]) => [short, name]));
  for (const name of Object.keys(files)) {
    assert.equal(renamed[name].replace(/\$[0-9a-z]+\$/g, short => original.get(short) ?? short), plain[name], name);
  }
});

test('a send function outside its component gets the router commands and uses its own names', () => {
  const { ChatView: code } = patched(everything, { files: movedPlaces });
  assert.match(code, /=sender\(environment,[^()]*,send,routerRead,routerClassify,routerArchive,routerInterrupt\)/);
  assert.match(code, /function sender\(environmentIn,[^()]*,sendIn,routerRead,routerClassify,routerArchive,routerInterrupt\)\{return async/);
  assert.ok(code.indexOf('routerRead=useAction(commands.routerInspect,quiet)') < code.indexOf('=sender('));
  const body = code.slice(code.indexOf('let route=null;'), code.indexOf('finally{await route?.dispose()}'));
  assert.match(body, /environment:environmentIn,thread:thread,draft:typeof draftTargetIn==="string"\?draftTargetIn:null,workspace:projectIn\.workspaceRoot/);
  assert.match(body, /existing:isServerIn,/);
  assert.match(body, /route\.send\(sendIn,command\)/);
  assert.doesNotMatch(body, /(?<![\w$.])(?:project|isServer|entries|draftTarget|queues|approvalsRef|setError|routeRef)(?![\w$:])/);
});

test('a moved function that is not called once with the same number of variables stops the installation', () => {
  const change = (from, to) => ({ ...movedPlaces, ChatView: movedPlaces.ChatView.map(place => place.replace(from, to)) });
  for (const files of [change('«sender»(«environment»,', '«sender»('), change('«handler»=', '«sender»(«x1»),«handler»=')]) {
    assert.throws(() => patched(everything, { files }), /does not pass its variables once/);
  }
});

test('every place is needed, and a missing one stops the installation', () => {
  for (const [name, code] of Object.entries(places)) code.forEach((place, i) => {
    if (code.indexOf(place) !== i || code.lastIndexOf(place) !== i || place.startsWith('(0,«react».useRef)')) return;
    assert.throws(() => patched(everything, { files: { ...places, [name]: code.toSpliced(i, 1) } }), /Unsupported T3 Code interface/, place);
  });
});

test('a place that fits twice stops the installation', () => {
  for (const place of ['if(«failure»===null&&«compact»){', 'let «needsWorktree»=«baseBranch»!==null;', places.ChatView.find(p => p.startsWith('m=«send»'))]) {
    assert.throws(() => patched(everything, { files: { ...places, ChatView: [...places.ChatView, place] } }), /places? for|exactly one/, place);
  }
});

test('a name that no pattern found is never written into the code', () => {
  search('first:aa,', file => {
    file.find('first:«value»,');
    assert.equal(file.names.value, 'aa');
    assert.throws(() => file.names.other, /no variable found for other/);
  });
});

test('other properties, classes and code may stand between', () => {
  search('f(ab,{size:12,children:x(`row one two`)})', file => {
    file.find('f(«value»,{«*»children:');
    file.find('`row«~»`');
    assert.equal(file.names.value, 'ab');
  });
  search('f(ab,{size:{a:1},children:1})', file => assert.throws(() => file.find('f(«value»,{«*»children:'), /has no/));
  search('one(a);two();three(b)', file => { file.find('one(«first»)«...»three(«last»)'); assert.equal(file.names.last, 'b'); });
});

test('patterns that disagree about a variable stop the installation', () => {
  search('first:aa,second:bb,', file => {
    file.find('first:«value»,');
    assert.throws(() => file.find('second:«value»,'), /has no/);
  });
  search('use(aa);use(bb);', file => assert.throws(() => file.find('use(«value»)', { repeated: true }), /two variables for value/));
  search('{one:aa}=x;{two:bb}=y;', file => {
    file.unpack({ one: 'value' });
    assert.throws(() => file.unpack({ two: 'value' }), /two variables for value/);
  });
});

test('a name never matches a part of a longer one', () => {
  search('call(ab);call(a);', file => {
    file.find('call(«value»);call(a);');
    assert.equal(file.names.value, 'ab');
  });
  search('x(ab,a)', file => assert.throws(() => file.find('x(«_v»b,a)'), /has no/));
  search('x(a,ab)', file => assert.throws(() => file.find('x(«_v»,«_v»)'), /has no/));
});

test('unpack needs one place with all properties', () => {
  search('{one:a,two:b}=x;{one:c}=y;', file => {
    file.unpack({ one: 'first', two: 'second' });
    assert.deepEqual({ ...file.names }, { first: 'a', second: 'b' });
  });
  search('{one:a}=x;{one:b}=y;', file => assert.throws(() => file.unpack({ one: 'value' }), /2 places that unpack one/));
  search('{oneMore:a}=x;', file => assert.throws(() => file.unpack({ one: 'value' }), /0 places that unpack one/));
});
