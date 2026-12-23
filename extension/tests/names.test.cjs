const test = require('node:test');
const assert = require('node:assert/strict');
const { places, patched } = require('./t3-code.cjs');
const { openAsset } = require('../patches/names.cjs');
const { features } = require('../patches/features.cjs');

const everything = root => { for (const { run } of features) run(root); };
const search = (code, run) => patched(root => run(openAsset(root, 'File')), { files: { File: [code] } });

test('a build that only renames variables gets the same patches', () => {
  // The real names are short and use $, which is special in replacements and expressions.
  const names = new Map();
  const rename = name => names.get(name) ?? names.set(name, '$' + names.size.toString(36) + '$').get(name);
  const plain = patched(everything), renamed = patched(everything, { rename });
  const original = new Map([...names].map(([name, short]) => [short, name]));
  for (const name of Object.keys(places)) {
    assert.equal(renamed[name].replace(/\$[0-9a-z]+\$/g, short => original.get(short) ?? short), plain[name], name);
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
