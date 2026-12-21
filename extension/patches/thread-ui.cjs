const fs = require('node:fs');
const path = require('node:path');
const AllCodexUsage = require('./sidebar-usage.cjs');
const routerWorkingTarget = require('./working-target.cjs');

function patchThreadUI(frontend) {
  const assets = path.join(frontend, 'assets');
  const names = fs.readdirSync(assets);
  function asset(prefix) {
    const matches = names.filter(name => name.startsWith(prefix + '-') && name.endsWith('.js'));
    if (matches.length !== 1) throw Error('Expected one ' + prefix);
    return path.join(assets, matches[0]);
  }
  function replaceOnce(source, anchor, replacement) {
    if (source.split(anchor).length !== 2) throw Error('Unsupported Nightly UI at ' + anchor);
    return source.replace(anchor, () => replacement);
  }

  const chatFile = asset('ChatView');
  const timelineFile = asset('ReadOnlyThreadTimeline');
  let chat = fs.readFileSync(chatFile, 'utf8');
  let timeline = fs.readFileSync(timelineFile, 'utf8');
  // Keep the label scoped to this timeline even when multiple chats are open.
  const row = 'className:m,children:[h,g]})}),t[14]=m,t[15]=h,t[16]=g,t[17]=_';
  timeline = replaceOnce(timeline, row, row.replace('[h,g]', '[h,(0,Z.jsx)(RouterWorkingTarget,{}),g]'));
  timeline += `
export const RouterTargetContext=(0,$.createContext)(null);
function RouterWorkingTarget(){
  return (0,$.use)(RouterTargetContext)?.target ?? null;
}
`;
  if (!chat.includes('modelLabel:Qd,effortLabel:$d') || !chat.includes('(0,$.jsx)(a2,{driverKind:') ||
      !chat.includes('projectedSubagents:_p,') ||
      !chat.includes('childSubagentShells:wp,') || !chat.includes('runs:Ev,latestRun:xi')) {
    throw Error('Unsupported Nightly run, delegation or provider bindings');
  }
  // Nightly's explicit option label helper also handles missing model catalogs.
  chat = replaceOnce(chat, 'My as on,', 'My as on,Py as routerEffortLabel,');
  chat = replaceOnce(chat, '(0,$.jsx)(w3,{value:Ku,children:(0,$.jsx)(sP,',
    '(0,$.jsx)(RouterThread,{threadId:la,selection:ei.modelSelection,effort:$d,runtime:Si,providers:Ns,runs:Ev,agents:_p,shells:wp,value:Ku,children:(0,$.jsx)(sP,');
  if (!chat.includes('activeThreadId:la,')) throw Error('Unsupported Nightly thread bindings');
  const details = 'className:`group/details-items`,children:[';
  chat = replaceOnce(chat, details, details + '(0,$.jsx)(RouterRunning,{threadId:e.threadId}),');
  chat = replaceOnce(chat, 'Xv=Gd?(0,$.jsx)(MM,{', 'Xv=Gd?(0,$.jsx)(RouterComposer,{');
  // When the parent turn ends, Nightly moves the single-task timer to the footer.
  const timer = 'ref:h4(l,n),className:`tabular-nums`}),(0,$.jsx)(k9,';
  chat = replaceOnce(chat, timer, timer.replace('(0,$.jsx)(k9,',
    'o?.kind==="subagent"?(0,$.jsx)(RouterBackgroundTarget,{taskId:o.taskId}):null,(0,$.jsx)(k9,'));
  chat = replaceOnce(chat, 'usage:n.usage?(0,$.jsx)(eI,{...e.usage,',
    'usage:n.usage?(0,$.jsx)(RouterUsage,{...e.usage,');
  chat += `
import {RouterTargetContext} from "./${path.basename(timelineFile)}";
${routerWorkingTarget.toString()}
function RouterBackgroundTarget({taskId}){
  const current=(0,Z.use)(RouterTargetContext);
  return taskId && current?.taskId===taskId ? (0,$.jsx)("span",{style:{display:"inline-flex",maxWidth:"32vw"},children:current.target}) : null;
}
// What each open chat is running, or will use next.
const routerRuns=new Map(),routerListeners=new Set();
function routerPublish(id,next){
  next ? routerRuns.set(id,next) : routerRuns.delete(id);
  for(const listener of routerListeners) listener();
}
function routerSubscribe(listener){
  routerListeners.add(listener);
  return ()=>routerListeners.delete(listener);
}
function useRouterRun(threadId){
  return (0,Z.useSyncExternalStore)(routerSubscribe,()=>routerRuns.get(threadId));
}
// Pinned to the top of Thread Details.
function RouterRunning({threadId}){
  const current=useRouterRun(threadId);
  const rows=current ? [["Account",current.account],["Model",current.model],["Effort",current.effort||"Default"]] : [];
  return (0,$.jsxs)("section",{className:"t3-router-running","aria-label":"Model Router",children:[
    (0,$.jsxs)("header",{children:[(0,$.jsx)("strong",{children:current?.running?"Running now":"Next message"}),
      (0,$.jsx)("span",{role:"status","data-running":Boolean(current?.running),children:current?.running?"Running":"Idle"})]}),
    current ? (0,$.jsx)("dl",{children:rows.map(([name,value])=>(0,$.jsxs)("div",{children:[
      (0,$.jsx)("dt",{children:name}),(0,$.jsx)("dd",{title:value,children:value||"Unknown"})]},name))})
      : (0,$.jsx)("p",{children:"Open a chat to see its account, model and effort."})
  ]});
}
// The same facts in one line at the top of the message box.
function RouterComposer(props){
  const current=useRouterRun(props.activeThreadId);
  const facts=current ? [["Account",current.account],["Model",current.model],["Effort",current.effort||"Default"]] : [];
  return (0,$.jsxs)($.Fragment,{children:[
    current ? (0,$.jsx)("div",{className:"t3-router-chat",children:(0,$.jsxs)("div",{role:"status","aria-label":"Model Router",children:[
      (0,$.jsx)("b",{"data-running":current.running,children:current.running?"Running":"Next"}),
      facts.map(([name,value])=>(0,$.jsxs)("span",{title:name+": "+(value||"Unknown"),children:[(0,$.jsx)("i",{children:name}),value||"Unknown"]},name))
    ]})}) : null,
    (0,$.jsx)(MM,{...props})
  ]});
}
function RouterThread({threadId,value,children,...props}){
  const active=routerWorkingTarget(props,routerEffortLabel);
  const {provider,account,label,taskId,running}=active;
  // Between runs, the runtime can still describe an earlier choice. Show the picker's.
  const shown=running ? active : routerWorkingTarget({...props,runtime:null,runs:[],agents:[]},routerEffortLabel);
  const model=shown.provider?.models?.find(m=>m.slug===shown.model)?.name||shown.model;
  (0,Z.useEffect)(()=>{
    if(!threadId) return;
    routerPublish(threadId,{running,account:shown.account,model,effort:shown.effort});
    return ()=>routerPublish(threadId,null);
  },[threadId,running,shown.account,model,shown.effort]);
  const icon=provider?.driver ? (0,$.jsx)(a2,{
    driverKind:provider.driver,displayName:account,accentColor:provider.accentColor,
    acpRegistryAgentId:provider.acpRegistryAgentId,acpRegistryIconUrl:provider.acpRegistryIconUrl,
    showBadge:false,className:"size-4 shrink-0",iconClassName:"size-4"
  }) : null;
  const target=label ? (0,$.jsxs)("span",{className:"t3-working-target",title:label,
    children:[icon,(0,$.jsx)("span",{className:"truncate",children:label})]}) : null;
  return (0,$.jsx)(RouterTargetContext,{value:{target,taskId},children:(0,$.jsx)(w3,{value,children})});
}
${AllCodexUsage.toString()}
function RouterUsage(props){
  return AllCodexUsage(props,{
    getProviders:(id,cwd)=>ns(tn(Ut.providersValueAtom(id))??Ea,cwd),
    useShowUsed:()=>x(iI),Section:RF,NativeUsage:eI,runtime:$
  });
}
`;
  fs.writeFileSync(timelineFile, timeline);
  fs.writeFileSync(chatFile, chat);
}

module.exports = { patchThreadUI };
