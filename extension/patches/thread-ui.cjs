const fs = require('node:fs');
const path = require('node:path');
const AllCodexUsage = require('./sidebar-usage.cjs');
const { routerPromptLabel, RouterPromptRail } = require('./prompt-rail.cjs');
const routerWorkingTarget = require('./working-target.cjs');

function patchThreadUI(frontend, nightly6627) {
  const pick = (before, after) => nightly6627 ? after : before;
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
  // Be is T3's state of the turns it has not loaded yet. It takes the place of yi, which the
  // prompts do not use, so they are drawn again when it changes.
  if (!timeline.includes(pick('historyControls:Be}=e,', 'historyControls:Ve}=e,'))) throw Error('Unsupported Nightly chat history');
  timeline = replaceOnce(timeline, pick('(0,Z.jsx)(b1,{ref:Vi,scrollNode:oi,items:Dr,hasPersistentGutter:yi,', '(0,Z.jsx)(D1,{ref:Bi,scrollNode:oi,items:Dr,hasPersistentGutter:vi,'),
    pick('(0,Z.jsx)(RouterPrompts,{ref:Vi,scrollNode:oi,items:Dr,history:Be,', '(0,Z.jsx)(RouterPrompts,{ref:Bi,scrollNode:oi,items:Dr,history:Ve,'));
  // T3 loads earlier turns while the chat scrolls up, and every row gets a new number. A jump
  // to a number then ends at another prompt. The list can follow the prompt's own key instead.
  timeline = replaceOnce(timeline, 'N.current?.scrollToIndex({index:e.rowIndex,', 'N.current?.scrollToKey({key:e.id,');
  timeline = replaceOnce(timeline, pick('t[471]!==N||t[472]!==yi||t[473]!==zi||t[474]!==Dr||', 't[472]!==N||t[473]!==vi||t[474]!==Ri||t[475]!==Dr||'), pick('t[471]!==N||t[472]!==Be||t[473]!==zi||t[474]!==Dr||', 't[472]!==N||t[473]!==Ve||t[474]!==Ri||t[475]!==Dr||'));
  timeline = replaceOnce(timeline, pick('t[471]=N,t[472]=yi,t[473]=zi,t[474]=Dr,', 't[472]=N,t[473]=vi,t[474]=Ri,t[475]=Dr,'), pick('t[471]=N,t[472]=Be,t[473]=zi,t[474]=Dr,', 't[472]=N,t[473]=Ve,t[474]=Ri,t[475]=Dr,'));
  timeline += `
${routerPromptLabel.toString()}
${RouterPromptRail.toString()}
function RouterPrompts(props){
  return RouterPromptRail(props,{React:$,runtime:Z,label:routerPromptLabel});
}
export const RouterTargetContext=(0,$.createContext)(null);
function RouterWorkingTarget(){
  return (0,$.use)(RouterTargetContext)?.target ?? null;
}
`;
  if (!chat.includes(pick('modelLabel:$d,effortLabel:tf', 'modelLabel:Rd,effortLabel:zd')) || !chat.includes(pick('(0,$.jsx)(fg,{driverKind:', '(0,$.jsx)(Kg,{driverKind:')) ||
      !chat.includes(pick('projectedSubagents:vp,', 'projectedSubagents:np,')) ||
      !chat.includes(pick('childSubagentShells:Op,', 'childSubagentShells:up,')) || !chat.includes(pick('runs:Ov,latestRun:ji', 'runs:Tv,latestRun:bi'))) {
    throw Error('Unsupported Nightly run, delegation or provider bindings');
  }
  // Nightly's explicit option label helper also handles missing model catalogs.
  chat = replaceOnce(chat, pick('Mk as rn,', 'MU as rn,'), pick('Mk as rn,zv as routerEffortLabel,', 'MU as rn,_y as routerEffortLabel,'));
  chat = replaceOnce(chat, pick('(0,$.jsx)(E3,{value:Ku,children:(0,$.jsx)(dP,', '(0,$.jsx)(M3,{value:Nu,children:(0,$.jsx)(gP,'),
    pick('(0,$.jsx)(RouterThread,{threadId:Sa,selection:ci.modelSelection,effort:tf,runtime:Ni,providers:Ks,runs:Ov,agents:vp,shells:Op,value:Ku,children:(0,$.jsx)(dP,', '(0,$.jsx)(RouterThread,{threadId:ra,selection:ni.modelSelection,effort:zd,runtime:xi,providers:Cs,runs:Tv,agents:np,shells:up,value:Nu,children:(0,$.jsx)(gP,'));
  if (!chat.includes(pick('activeThreadId:Sa,', 'activeThreadId:ra,'))) throw Error('Unsupported Nightly thread bindings');
  const details = 'className:`group/details-items`,children:[';
  chat = replaceOnce(chat, details, details + '(0,$.jsx)(RouterRunning,{threadId:e.threadId}),');
  chat = replaceOnce(chat, pick('Jv=Yd?(0,$.jsx)(IM,{', 'qv=Nd?(0,$.jsx)(VM,{'), pick('Jv=Yd?(0,$.jsx)(RouterComposer,{', 'qv=Nd?(0,$.jsx)(RouterComposer,{'));
  // ja is the account, model and options the message box will send.
  if (!chat.includes(pick('activeThreadId:b,activeThread:x,', 'activeThreadId:C,activeThread:w,'))) throw Error('Unsupported Nightly message box');
  chat = replaceOnce(chat, pick('let ja=Aa,Na=Bi,', 'let Aa=Oa,ja=Li,'), pick('let ja=Aa,routerPick=useRouterPick(b,ja),Na=Bi,', 'let Aa=Oa,routerPick=useRouterPick(C,Aa),ja=Li,'));
  // When the parent turn ends, Nightly moves the single-task timer to the footer.
  const timer = pick('ref:e4(l,n,e.locale),className:`tabular-nums`}),(0,$.jsx)(F9,', 'ref:s4(u,n,e.locale),className:`tabular-nums`}),(0,$.jsx)(H9,');
  chat = replaceOnce(chat, timer, timer.replace(pick('(0,$.jsx)(F9,', '(0,$.jsx)(H9,'),
    pick('o?.task.kind==="subagent"?(0,$.jsx)(RouterBackgroundTarget,{taskId:o.task.taskId}):null,(0,$.jsx)(F9,', 's?.task.kind==="subagent"?(0,$.jsx)(RouterBackgroundTarget,{taskId:s.task.taskId}):null,(0,$.jsx)(H9,')));
  chat = replaceOnce(chat, pick('usage:n.usage?(0,$.jsx)(iI,{...e.usage,', 'usage:n.usage?(0,$.jsx)(lI,{...e.usage,'),
    'usage:n.usage?(0,$.jsx)(RouterUsage,{...e.usage,');
  chat += `
import {RouterTargetContext} from "./${path.basename(timelineFile)}";
${routerWorkingTarget.toString()}
function RouterBackgroundTarget({taskId}){
  const current=(0,Z.use)(RouterTargetContext);
  return taskId && current?.taskId===taskId ? (0,$.jsx)("span",{style:{display:"inline-flex",maxWidth:"32vw"},children:current.target}) : null;
}
// What each open chat is running, or will use next, and what its message box has picked.
const routerRuns=new Map(),routerPicks=new Map(),routerListeners=new Set();
function routerPublish(store,id,next){
  next ? store.set(id,next) : store.delete(id);
  for(const listener of routerListeners) listener();
}
function routerSubscribe(listener){
  routerListeners.add(listener);
  return ()=>routerListeners.delete(listener);
}
function useRouterRun(threadId){
  return (0,Z.useSyncExternalStore)(routerSubscribe,()=>routerRuns.get(threadId));
}
// A new chat has no saved account and model yet. Only its message box knows them.
function useRouterPick(threadId,selection){
  (0,Z.useEffect)(()=>{
    if(!threadId) return;
    routerPublish(routerPicks,threadId,selection);
    return ()=>routerPublish(routerPicks,threadId,null);
  },[threadId,selection]);
}
function RouterFacts({current}){
  const rows=[["Account",current.account],["Model",current.model],["Effort",current.effort||"Default"]];
  return (0,$.jsx)("dl",{children:rows.map(([name,value])=>(0,$.jsxs)("div",{children:[
    (0,$.jsx)("dt",{children:name}),(0,$.jsx)("dd",{title:value,children:value||"Unknown"})]},name))});
}
// Threads whose Thread Details are open. Those show the card themselves.
const routerDetails=new Map();
function routerShowDetails(id,change){
  const count=(routerDetails.get(id)??0)+change;
  count>0 ? routerDetails.set(id,count) : routerDetails.delete(id);
  for(const listener of routerListeners) listener();
}
// Pinned to the top of Thread Details.
function RouterRunning({threadId}){
  const current=useRouterRun(threadId);
  (0,Z.useEffect)(()=>{
    routerShowDetails(threadId,1);
    return ()=>routerShowDetails(threadId,-1);
  },[threadId]);
  return (0,$.jsxs)("section",{className:"t3-router-running","aria-label":"Model Router",children:[
    (0,$.jsxs)("header",{children:[(0,$.jsx)("strong",{children:current?.running?"Running now":"Next message"}),
      (0,$.jsx)("span",{role:"status","data-running":Boolean(current?.running),children:current?.running?"Running":"Idle"})]}),
    current ? (0,$.jsx)(RouterFacts,{current})
      : (0,$.jsx)("p",{children:"Open a chat to see its account, model and effort."})
  ]});
}
// The same card at the top right of the chat, so it shows without opening
// Thread Details. It starts as one line where it would cover messages.
const routerCardKey="t3-router-card";
function RouterCard({threadId}){
  const current=useRouterRun(threadId);
  const inDetails=(0,Z.useSyncExternalStore)(routerSubscribe,()=>routerDetails.has(threadId));
  const [room,setRoom]=(0,Z.useState)(false);
  const [picked,setPicked]=(0,Z.useState)(null);
  const card=(0,Z.useRef)(null);
  const shown=Boolean(current)&&!inDetails;
  (0,Z.useLayoutEffect)(()=>{
    const pane=shown&&card.current?.parentElement;
    if(!pane) return;
    // The message box is as wide as the messages. T3's chat width setting changes both.
    const column=pane.parentElement?.querySelector("[data-chat-composer-stack]");
    const measure=()=>{
      const box=pane.getBoundingClientRect();
      const side=column ? box.right-column.getBoundingClientRect().right : (box.width-800)/2;
      // The card, its margin and a gap to the messages.
      setRoom(side>=246);
    };
    measure();
    const observer=new ResizeObserver(measure);
    observer.observe(pane);
    if(column) observer.observe(column);
    return ()=>observer.disconnect();
  },[shown]);
  if(!shown) return null;
  let saved=null;
  try{ saved=localStorage.getItem(routerCardKey); }catch{}
  const open=picked??(room&&saved!=="closed");
  const toggle=()=>{
    setPicked(!open);
    try{ if(room) open ? localStorage.setItem(routerCardKey,"closed") : localStorage.removeItem(routerCardKey); }catch{}
  };
  return (0,$.jsxs)("section",{ref:card,className:"t3-router-running t3-router-card","aria-label":"Model Router","data-open":open,"data-room":room,children:[
    (0,$.jsxs)("button",{type:"button","aria-expanded":open,title:open?"Show less":"Show account, model and effort",onClick:toggle,children:[
      (0,$.jsx)("span",{"data-running":current.running}),
      (0,$.jsx)("strong",{role:"status",children:current.running?"Running now":"Next message"}),
      open ? null : (0,$.jsx)("em",{children:current.model||current.account}),
      (0,$.jsx)("svg",{viewBox:"0 0 12 12","aria-hidden":true,children:(0,$.jsx)("path",{d:open?"M2.5 7.5 6 4l3.5 3.5":"M2.5 4.5 6 8l3.5-3.5"})})
    ]}),
    open ? (0,$.jsx)(RouterFacts,{current}) : null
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
    (0,$.jsx)(${pick('IM', 'VM')},{...props})
  ]});
}
function RouterThread({threadId,value,children,...props}){
  const active=routerWorkingTarget(props,routerEffortLabel);
  const {provider,account,label,taskId,running}=active;
  // Between runs, the runtime can still describe an earlier choice. Show the picker's.
  const picked=(0,Z.useSyncExternalStore)(routerSubscribe,()=>routerPicks.get(threadId));
  const shown=running ? active : routerWorkingTarget({...props,...(picked?{selection:picked,effort:null}:null),runtime:null,runs:[],agents:[]},routerEffortLabel);
  const model=shown.provider?.models?.find(m=>m.slug===shown.model)?.name||shown.model;
  (0,Z.useEffect)(()=>{
    if(!threadId) return;
    routerPublish(routerRuns,threadId,{running,account:shown.account,model,effort:shown.effort});
    return ()=>routerPublish(routerRuns,threadId,null);
  },[threadId,running,shown.account,model,shown.effort]);
  const icon=provider?.driver ? (0,$.jsx)(${pick('fg', 'Kg')},{
    driverKind:provider.driver,displayName:account,accentColor:provider.accentColor,
    acpRegistryAgentId:provider.acpRegistryAgentId,acpRegistryIconUrl:provider.acpRegistryIconUrl,
    showBadge:false,className:"size-4 shrink-0",iconClassName:"size-4"
  }) : null;
  const target=label ? (0,$.jsxs)("span",{className:"t3-working-target",title:label,
    children:[icon,(0,$.jsx)("span",{className:"truncate",children:label})]}) : null;
  return (0,$.jsxs)(RouterTargetContext,{value:{target,taskId},children:[(0,$.jsx)(${pick('E3', 'M3')},{value,children}),threadId?(0,$.jsx)(RouterCard,{threadId},threadId):null]});
}
${AllCodexUsage.toString()}
function RouterUsage(props){
  return AllCodexUsage(props,{
    getProviders:(id,cwd)=>${pick('mt(wi(je.providersValueAtom(id))??ou,cwd)', 'Hn(sd(Be.providersValueAtom(id))??Su,cwd)')},
    useShowUsed:()=>${pick('Ar(cI),Section:HF,NativeUsage:iI', 'Nr(pI),Section:qF,NativeUsage:lI')},runtime:$
  });
}
`;
  fs.writeFileSync(timelineFile, timeline);
  fs.writeFileSync(chatFile, chat);
}

module.exports = { patchThreadUI };
