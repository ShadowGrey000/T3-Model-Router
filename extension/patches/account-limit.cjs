const { openAsset } = require('./names.cjs');

// The picker has a provider snapshot for each account, even with the sidebar closed.
function accountLimit(limits) {
  const windows = !limits?.unavailable && Array.isArray(limits?.windows) ? limits.windows : [];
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
  const picker = openAsset(frontend, 'ProviderModelPicker');
  const { names: n, find, replace } = picker;
  const button = find('«button»=(0,«jsx».jsx)(«_i»,{className:«style»,"data-provider-accent-color":«props».entry.accentColor,');
  find('«aria»=«_r»||«_a»?«label»:«props».entry.displayName');
  const cached = '«_c»[«#»]=«icon»):«icon»=«_c»[«#»]';
  const check = '«_c»[«#»]!==«_i»||«_c»[«#»]!==«_d»||«_c»[«#»]!==«props».entry.accentColor';
  // The next memo check can share the previous statement via a comma.
  const icon = find(cached + (picker.has(cached + ',' + check) ? ',' : ';let «button»;') + check);
  const split = icon.indexOf(']', icon.indexOf('):') + 2) + 1;
  replace(icon, icon.slice(0, split) + `;
    const overallLimit=accountLimit(${n.props}.entry.snapshot?.usageLimits);
    ${n.aria}+=" · "+overallLimit.detail;
    ${n.label}+=" · "+overallLimit.detail;
    ${n.icon}=(0,${n.jsx}.jsxs)(${n.jsx}.Fragment,{children:[${n.icon},(0,${n.jsx}.jsx)("span",{
      className:"t3-account-limit","aria-hidden":true,
      style:{color:overallLimit.color},children:overallLimit.text
    })]});
    ` + icon.slice(split + 1));
  replace(button, button.replace(`className:${n.style},`, () => `className:${n.style}+" t3-account-button",`));
  picker.append('\n' + accountLimit.toString() + '\n');
  picker.save();
}
module.exports = { patchPicker, accountLimit };
