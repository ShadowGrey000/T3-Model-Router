const path = require('node:path');
const AllCodexUsage = require('./sidebar-usage.cjs');
const { openAsset } = require('./names.cjs');
const { routerPromptLabel, RouterPromptRail } = require('./prompt-rail.cjs');
const routerWorkingTarget = require('./working-target.cjs');

// Each function adds one feature and finds all of its own places. When one does not fit a
// T3 Code build, the others still do. features.cjs says which ones build on another.

/** Changes `before` to `after` inside the one place that fits the pattern. */
function change(asset, pattern, before, after) {
  const place = asset.find(pattern);
  const text = before(asset.names);
  if (place.split(text).length !== 2) throw Error('Unsupported T3 Code interface: ' + text);
  asset.replace(place, place.replace(text, () => after(asset.names)));
}

// The account and model beside "Working" in the conversation.
function patchWorkingRow(frontend) {
  const timeline = openAsset(frontend, 'ReadOnlyThreadTimeline');
  // Keep the label scoped to this timeline even when multiple chats are open.
  change(timeline, '(«setup»=«_o»?(0,«jsx».jsx)(«_s»,{snapshot:«_o»}):null,«...»(0,«jsx».jsxs)(`div`,{className:«_m»,children:[«label»,«setup»]})',
    n => `[${n.label},`, n => `[${n.label},(0,${n.jsx}.jsx)(RouterWorkingTarget,{}),`);
  timeline.find('(0,«react».useRef)(«_v»)', { repeated: true });
  timeline.append(`
function RouterWorkingTarget(){
  return (0,${timeline.names.react}.use)(RouterTargetContext)?.target ?? null;
}
`);
  timeline.save();
}

// Prompt navigation at the right edge of the conversation.
function patchPromptRail(frontend) {
  const timeline = openAsset(frontend, 'ReadOnlyThreadTimeline');
  const { names: n, find, has, replace } = timeline;
  find('(0,«react».useRef)(«_v»)', { repeated: true });
  // T3's state of the turns it has not loaded yet. It takes the place of the gutter, which the
  // prompts do not use, so they are drawn again when it changes.
  find('historyControls:«history»}=');
  // Newer builds keep the jump in a function of its own.
  const jump = '.current?.scrollToIndex({index:«_e».rowIndex,animated:!window.matchMedia(`(prefers-reduced-motion: reduce)`).matches,viewOffset:24})}';
  const ownJump = 'function «jump»(«_leave»,«_list»){return «_e»=>{«_leave»(),«_list»' + jump;
  const separate = has(ownJump);
  // Since Nightly 7098 the strip also knows the environment of its chat.
  const own = has('ref:«_ref»,environmentId:«_env»,scrollNode:«_scroll»,');
  const regroup = has('stripMap:«_map»,onMarksRegroup:«_regroup»,onSelect:');
  const callback = separate ? '«jump»(«_leave»,«list»)'
    : has('onSelect:function(«_a»,«_b»){return «_e»=>{«_a»(),«_b»' + jump)
      ? 'function(«_a»,«_b»){return «_e»=>{«_a»(),«_b»' + jump + '}(«_leave»,«list»)'
      : '«_e»=>{«_leave»(),«list»' + jump;
  const rail = find((own ? '«_c»[«#»]!==«_env»||' : '') + '«_c»[«#»]!==«list»||«_c»[«#»]!==«gutter»||«_c»[«#»]!==«_hit»||«_c»[«#»]!==«_items»||«_c»[«#»]!==«_map»||«_c»[«#»]!==«_leave»||' +
    (regroup ? '«_c»[«#»]!==«_regroup»||' : '') + '«_c»[«#»]!==«_scroll»?' +
    '(«_strip»=«_scroll»?(0,«jsx».jsx)(«rail»,{ref:«_ref»,' + (own ? 'environmentId:«_env»,' : '') +
    'scrollNode:«_scroll»,items:«_items»,hasPersistentGutter:«gutter»,hitStrip:«_hit»,stripMap:«_map»,' +
    (regroup ? 'onMarksRegroup:«_regroup»,' : '') + 'onSelect:' + callback + '}):null,' + (own ? '«_c»[«#»]=«_env»,' : '') + '«_c»[«#»]=«list»,«_c»[«#»]=«gutter»,');
  // T3 loads earlier turns while the chat scrolls up, and every row gets a new number. A jump
  // to a number then ends at another prompt. The list can follow the prompt's own key instead.
  const byKey = code => code.replace(/scrollToIndex\(\{index:([\w$]+)\.rowIndex,/, (_, item) => `scrollToKey({key:${item}.id,`);
  replace(rail, byKey(rail).replace(`(${n.rail},{`, () => '(RouterPrompts,{')
    .replace(`hasPersistentGutter:${n.gutter},`, () => `history:${n.history},`)
    .replace(`]!==${n.gutter}||`, () => `]!==${n.history}||`)
    .replace(`]=${n.gutter},`, () => `]=${n.history},`));
  if (separate) {
    const moved = find(ownJump);
    replace(moved, byKey(moved));
  }
  timeline.append(`
${routerPromptLabel.toString()}
${RouterPromptRail.toString()}
function RouterPrompts(props){
  return RouterPromptRail(props,{React:${n.react},runtime:${n.jsx},label:routerPromptLabel});
}
`);
  timeline.save();
}

// T3's own helper for the name of an effort also handles missing model catalogs.
function findEffortLabel(owner) {
  owner.find('function «effortLabel»(«_e»,«_t»=[]){let «_n»=[...«_t».flatMap(«_i»=>«_i».type===`select`&&«_i».role===`reasoning`?[«_i».id]:[])');
  return owner.exported(owner.names.effortLabel);
}

// What each chat runs or will use next, and the card at the top right of the chat.
function patchRunning(frontend) {
  const timeline = openAsset(frontend, 'ReadOnlyThreadTimeline');
  timeline.find('(0,«react».useRef)(«_v»)', { repeated: true });
  timeline.append(`
export const RouterTargetContext=(0,${timeline.names.react}.createContext)(null);
`);
  timeline.save();
  const owner = openAsset(frontend, 'ownerWindow');
  const effortLabel = findEffortLabel(owner);
  const chat = openAsset(frontend, 'ChatView');
  const { names: n, find } = chat;
  find('«threadId»=«thread»?.id??null,«_a»=«isServer»?Math.max(');
  find('«runtime»=«isServer»?«_u»:«thread»?.runtime??null,');
  find('«providers»=«_visible»((«_x»===void 0?void 0:«_m».get(«_x»))??«_none»,');
  find('«effort»=«thread»===void 0?null:«_p»(«thread».modelSelection,');
  find('modelLabel:«_m»,effortLabel:«effort»,');
  find('projectedSubagents:«agents»,');
  find('childSubagentShells:«shells»,', { repeated: true });
  find('runs:«runs»,latestRun:«_l»,');
  find('(0,«jsx».jsx)(«icon»,{driverKind:', { repeated: true });
  find('(0,«react».useRef)(«_v»)', { repeated: true });
  change(chat, '(0,«jsx».jsx)(«context»,{«*»children:(0,«jsx».jsx)(«_timeline»,{turnNavigationRef:', () => `(${n.context},{`, () =>
    `(RouterThread,{router:{threadId:${n.threadId},selection:${n.thread}.modelSelection,effort:${n.effort},runtime:${n.runtime},providers:${n.providers},runs:${n.runs},agents:${n.agents},shells:${n.shells}},`);
  chat.append(`
import {RouterTargetContext} from "./${path.basename(timeline.file)}";
import {${effortLabel} as routerEffortLabel} from "./${path.basename(owner.file)}";
const routerJsx=${n.jsx},routerReact=${n.react};
${routerWorkingTarget.toString()}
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
  return routerReact.useSyncExternalStore(routerSubscribe,()=>routerRuns.get(threadId));
}
// A new chat has no saved account and model yet. Only its message box knows them.
function useRouterPick(threadId,selection){
  routerReact.useEffect(()=>{
    if(!threadId) return;
    routerPublish(routerPicks,threadId,selection);
    return ()=>routerPublish(routerPicks,threadId,null);
  },[threadId,selection]);
}
function RouterFacts({current}){
  const rows=[["Account",current.account],["Model",current.model],["Effort",current.effort||"Default"]];
  return routerJsx.jsx("dl",{children:rows.map(([name,value])=>routerJsx.jsxs("div",{children:[
    routerJsx.jsx("dt",{children:name}),routerJsx.jsx("dd",{title:value,children:value||"Unknown"})]},name))});
}
// Threads whose Thread Details are open. The card makes way for those.
const routerDetails=new Map();
function routerShowDetails(id,change){
  const count=(routerDetails.get(id)??0)+change;
  count>0 ? routerDetails.set(id,count) : routerDetails.delete(id);
  for(const listener of routerListeners) listener();
}
// The card at the top right of the chat. It starts as one line where it would cover messages.
const routerCardKey="t3-router-card";
function RouterCard({threadId}){
  const current=useRouterRun(threadId);
  const inDetails=routerReact.useSyncExternalStore(routerSubscribe,()=>routerDetails.has(threadId));
  const [room,setRoom]=routerReact.useState(false);
  const [picked,setPicked]=routerReact.useState(null);
  const card=routerReact.useRef(null);
  const shown=Boolean(current)&&!inDetails;
  routerReact.useLayoutEffect(()=>{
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
  return routerJsx.jsxs("section",{ref:card,className:"t3-router-running t3-router-card","aria-label":"Model Router","data-open":open,"data-room":room,children:[
    routerJsx.jsxs("button",{type:"button","aria-expanded":open,title:open?"Show less":"Show account, model and effort",onClick:toggle,children:[
      routerJsx.jsx("span",{"data-running":current.running}),
      routerJsx.jsx("strong",{role:"status",children:current.running?"Running now":"Next message"}),
      open ? null : routerJsx.jsx("em",{children:current.model||current.account}),
      routerJsx.jsx("svg",{viewBox:"0 0 12 12","aria-hidden":true,children:routerJsx.jsx("path",{d:open?"M2.5 7.5 6 4l3.5 3.5":"M2.5 4.5 6 8l3.5-3.5"})})
    ]}),
    open ? routerJsx.jsx(RouterFacts,{current}) : null
  ]});
}
// A build can change the shape of this data. The chat itself must still open then.
function routerTarget(props){
  try{ return routerWorkingTarget(props,routerEffortLabel); }
  catch{ return {account:"",model:"",effort:"",label:"",running:false}; }
}
// \`native\` is whatever T3 gives its own provider at this place.
function RouterThread({router:{threadId,...props},children,...native}){
  const active=routerTarget(props);
  const {provider,account,label,taskId,running}=active;
  // Between runs, the runtime can still describe an earlier choice. Show the picker's.
  const picked=routerReact.useSyncExternalStore(routerSubscribe,()=>routerPicks.get(threadId));
  const shown=running ? active : routerTarget({...props,...(picked?{selection:picked,effort:null}:null),runtime:null,runs:[],agents:[]});
  const model=shown.provider?.models?.find(m=>m.slug===shown.model)?.name||shown.model;
  routerReact.useEffect(()=>{
    if(!threadId) return;
    routerPublish(routerRuns,threadId,{running,account:shown.account,model,effort:shown.effort});
    return ()=>routerPublish(routerRuns,threadId,null);
  },[threadId,running,shown.account,model,shown.effort]);
  const icon=provider?.driver ? routerJsx.jsx(${n.icon},{
    driverKind:provider.driver,displayName:account,accentColor:provider.accentColor,
    acpRegistryAgentId:provider.acpRegistryAgentId,acpRegistryIconUrl:provider.acpRegistryIconUrl,
    showBadge:false,className:"size-4 shrink-0",iconClassName:"size-4"
  }) : null;
  const target=label ? routerJsx.jsxs("span",{className:"t3-working-target",title:label,
    children:[icon,routerJsx.jsx("span",{className:"truncate",children:label})]}) : null;
  return routerJsx.jsxs(RouterTargetContext,{value:{target,taskId},children:[routerJsx.jsx(${n.context},{...native,children}),threadId?routerJsx.jsx(RouterCard,{threadId},threadId):null]});
}
`);
  chat.save();
}

// Tells the card at the top right of the chat to make way for open Thread Details.
function patchDetailsOpen(frontend) {
  const chat = openAsset(frontend, 'ChatView');
  chat.find('(0,«jsx».jsx)(«_u»,{...«details».usage,environmentId:«details».environmentId,');
  change(chat, 'className:`group/details-items«~»`,children:[', () => 'children:[',
    n => `children:[(0,${n.jsx}.jsx)(RouterDetailsOpen,{threadId:${n.details}.threadId}),`);
  chat.append(`
function RouterDetailsOpen({threadId}){
  routerReact.useEffect(()=>{
    routerShowDetails(threadId,1);
    return ()=>routerShowDetails(threadId,-1);
  },[threadId]);
  return null;
}
`);
  chat.save();
}

// Limit bars in Thread Details.
function patchUsageBars(frontend) {
  const chat = openAsset(frontend, 'ChatView');
  const { names: n, find } = chat;
  change(chat, '«_n».usage?(0,«jsx».jsx)(«usage»,{...«details».usage,environmentId:«details».environmentId,', () => `(${n.usage},{`, () => '(RouterUsage,{');
  find('=«visible»(«useValue»(«config».providersValueAtom(«_n»))??«none»,«_o»),«_u»=«useSetting»(«showUsed»)');
  find('let «_o»=«section»,«_k»;«_c»[«#»]===«_s»?«_k»=«_c»[«#»]:(«_k»=«_s»({$_hash:`«~»`,$_tree:`Usage limits`})');
  find('(0,«jsx».jsx)(«icon»,{driverKind:', { repeated: true });
  find('(0,«react».useRef)(«_v»)', { repeated: true });
  chat.append(`
${AllCodexUsage.toString()}
const routerUsageOrderKey="t3-router-usage-order",routerUsageOrderListeners=new Set();
let routerUsageOrderFallback="limit";
function getRouterUsageOrder(){
  try{ return localStorage.getItem(routerUsageOrderKey)==="account"?"account":"limit"; }catch{ return routerUsageOrderFallback; }
}
function setRouterUsageOrder(next){
  const value=next==="account"?"account":"limit";
  routerUsageOrderFallback=value;
  try{ value==="account" ? localStorage.setItem(routerUsageOrderKey,"account") : localStorage.removeItem(routerUsageOrderKey); }catch{}
  for(const listener of routerUsageOrderListeners) listener();
}
function subscribeRouterUsageOrder(listener){
  routerUsageOrderListeners.add(listener);
  return ()=>routerUsageOrderListeners.delete(listener);
}
function RouterUsage(props){
  // The times until a reset count down while nothing else changes.
  const [,tick]=${n.react}.useState(0);
  ${n.react}.useEffect(()=>{
    const timer=setInterval(()=>tick(Date.now()),30000);
    return ()=>clearInterval(timer);
  },[]);
  const groupBy=${n.react}.useSyncExternalStore(subscribeRouterUsageOrder,getRouterUsageOrder);
  const runtime=${n.jsx},providers=${n.visible}(${n.useValue}(${n.config}.providersValueAtom(props.environmentId))??${n.none},props.cwd),showUsed=${n.useSetting}(${n.showUsed});
  try{
    return AllCodexUsage(props,{getProviders:()=>providers,useShowUsed:()=>showUsed,Section:${n.section},NativeUsage:${n.usage},Icon:${n.icon},runtime,groupBy,onGroupByChange:setRouterUsageOrder});
  }catch{ return runtime.jsx(${n.usage},props); }
}
`);
  chat.save();
}

// The line at the top of the message box.
function patchComposerLine(frontend) {
  const chat = openAsset(frontend, 'ChatView');
  const { names: n } = chat;
  change(chat, '=«_d»?(0,«jsx».jsx)(«composer»,{«*»canOperateThread:', () => `(${n.composer},{`, () => '(RouterComposer,{');
  chat.append(`
// The same facts in one line at the top of the message box.
function RouterComposer(props){
  const current=useRouterRun(props.activeThreadId);
  const facts=current ? [["Account",current.account],["Model",current.model],["Effort",current.effort||"Default"]] : [];
  return routerJsx.jsxs(routerJsx.Fragment,{children:[
    current ? routerJsx.jsx("div",{className:"t3-router-chat",children:routerJsx.jsxs("div",{role:"status","aria-label":"Model Router",children:[
      routerJsx.jsx("b",{"data-running":current.running,children:current.running?"Running":"Next"}),
      facts.map(([name,value])=>routerJsx.jsxs("span",{title:name+": "+(value||"Unknown"),children:[routerJsx.jsx("i",{children:name}),value||"Unknown"]},name))
    ]})}) : null,
    routerJsx.jsx(${n.composer},{...props})
  ]});
}
`);
  chat.save();
}

// The account, model and options that the message box has picked but not sent yet.
function patchPick(frontend) {
  const chat = openAsset(frontend, 'ChatView');
  chat.unpack({ forceExpandedOnMobile: '_mobile', activeThreadId: 'composerThread', activeThread: '_thread' });
  change(chat, '«_o»=«_m».modelOptionsForDispatch,«picked»;«...»(«picked»=«_make»(«_j»,«_i»,«_o»),«_c»[«#»]=«_j»,«_c»[«#»]=«_i»,«_c»[«#»]=«_o»,«_c»[«#»]=«picked»):«picked»=«_c»[«#»];let «_p»=«picked»,',
    () => ';let ', n => `;useRouterPick(${n.composerThread},${n.picked});let `);
  chat.save();
}

// When the parent turn ends, Nightly moves the single-task timer to the footer.
function patchBackgroundTask(frontend) {
  const chat = openAsset(frontend, 'ChatView');
  change(chat, 'className:`tabular-nums«~»`}),(0,«jsx».jsx)(«_h»,{«*»lineLabel:«_t»?void 0:«task»?.task.label})',
    () => '}),', n => `}),${n.task}?.task.kind==="subagent"?(0,${n.jsx}.jsx)(RouterBackgroundTarget,{taskId:${n.task}.task.taskId}):null,`);
  chat.append(`
function RouterBackgroundTarget({taskId}){
  const current=routerReact.use(RouterTargetContext);
  return taskId && current?.taskId===taskId ? routerJsx.jsx("span",{style:{display:"inline-flex",maxWidth:"32vw"},children:current.target}) : null;
}
`);
  chat.save();
}

module.exports = {
  patchRunning, patchWorkingRow, patchPromptRail, patchDetailsOpen, patchUsageBars, patchComposerLine, patchPick, patchBackgroundTask,
};
