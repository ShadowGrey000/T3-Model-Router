const fs = require('node:fs');
const path = require('node:path');

// The picker has a provider snapshot for each account, even with the sidebar closed.
function accountLimit(limits) {
  const windows = limits?.unavailable ? [] : (limits?.windows ?? []);
  const rows = windows.filter(w => Number.isFinite(w?.usedPercent)).map(w => {
    const left = Math.max(0, Math.min(100, 100 - w.usedPercent));
    const label = w.label?.trim() || w.id || w.kind || 'Limit';
    return { left, label };
  });
  if (!rows.length) return { text: '—', color: 'var(--muted-foreground)', detail: 'Usage unavailable' };
  const left = Math.min(...rows.map(row => row.left));
  const percent = n => n > 0 && n < 1 ? '<1%' : Math.round(n) + '%';
  return {
    text: percent(left),
    color: left <= 10 ? '#ef6666' : left <= 25 ? '#e9ad49' : '#48b99b',
    detail: 'Lowest remaining limit · ' + rows.map(row => row.label + ' ' + percent(row.left)).join(' · ')
  };
}

function patchPicker(frontend) {
  const assets = path.join(frontend, 'assets');
  const files = fs.readdirSync(assets).filter(name => /^ProviderModelPicker-.*\.js$/.test(name));
  if (files.length !== 1) throw Error('Expected one model picker');
  const file = path.join(assets, files[0]);
  let source = fs.readFileSync(file, 'utf8');
  function replaceOnce(anchor, replacement) {
    if (source.split(anchor).length !== 2) throw Error('Unsupported picker at ' + anchor);
    source = source.replace(anchor, () => replacement);
  }
  // u is the tooltip and v the aria label. A build that renames them must not append to a class.
  if (!source.includes('v=r||o?u:e.entry.displayName')) throw Error('Unsupported picker labels');
  // Insert after the icon memo. The next memo compares both the icon and aria label.
  replaceOnce('b=t[37];let x;t[38]!==i', `b=t[37];
    const overallLimit=accountLimit(e.entry.snapshot?.usageLimits);
    v+=" · "+overallLimit.detail;
    u+=" · "+overallLimit.detail;
    b=(0,Q.jsxs)(Q.Fragment,{children:[b,(0,Q.jsx)("span",{
      className:"t3-account-limit","aria-hidden":true,
      style:{color:overallLimit.color},children:overallLimit.text
    })]});
    let x;t[38]!==i`);
  replaceOnce('className:l,"data-provider-accent-color":e.entry.accentColor',
    'className:l+" t3-account-button","data-provider-accent-color":e.entry.accentColor');
  fs.writeFileSync(file, source + '\n' + accountLimit.toString() + '\n');
}
module.exports = { patchPicker, accountLimit };

module.exports.patchRecovery = function(frontend) {
  const assets = path.join(frontend, 'assets');
  const files = fs.readdirSync(assets).filter(name => /^ChatView-.*\.js$/.test(name));
  if (files.length !== 1) throw Error('Expected one ChatView');
  const file = path.join(assets, files[0]);
  const source = fs.readFileSync(file, 'utf8');
  const anchor = 'let g=h,_;t[8]!==s||t[9]!==o||t[10]!==r||t[11]!==n||t[12]!==f||t[13]!==g?';
  if (source.split(anchor).length !== 2 || !source.includes('function KS(e){let t=(0,Q.c)(39),{runId:n,resetAt:r')) throw Error('Unsupported limit banner');
  const hook = 'let g=h,_;(0,Z.useEffect)(()=>{if(f||g||m||d)return;const timer=setTimeout(()=>window.dispatchEvent(new CustomEvent("router-native-limit",{detail:{run:n,resetAt:r}})),1800);return()=>clearTimeout(timer)},[n,r,f,g,m,d]);';
  fs.writeFileSync(file, source.replace(anchor,hook + anchor.slice('let g=h,_;'.length)));
};
