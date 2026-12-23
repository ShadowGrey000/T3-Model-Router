const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

// The places in T3 Code that the patches look for, and nothing else. «name» becomes a variable.
const places = {
  ownerWindow: [
    'confirmSideChatTurn:«command»(`confirm-side-chat-turn`,«c1»),startTurn:«command»(`start-turn`,«c2»),',
    'yield*«readThread»(e.threadId,{fields:[`runs`]}).pipe(«timeout»(2e3))',
    'function «canHandoff»(e){if(e==null)return!1;let t=«c3»(e);return t===null?«c4»(e)===null?e.thread.historyOrigin===',
    '«sendMessage»=«effect»(`EnvironmentCommands.dispatchMessage`)(function*(e,t){let n=yield*«c5»,r=«dispatch»(e).pipe(',
    'function «effortLabel»(e,t=[]){let n=[...t.flatMap(e=>e.type===`select`&&e.role===`reasoning`?[e.id]:[])',
    'export{«c1» as aa,«effortLabel» as bb}',
  ],
  ProviderModelPicker: [
    '«aria»=«p1»||«p2»?«label»:«props».entry.displayName',
    't[36]=«icon»):«icon»=t[36];let «button»;t[37]!==«p3»||t[38]!==«p4»||t[39]!==«props».entry.accentColor',
    '«button»=(0,«jsx».jsx)(«p3»,{className:«style»,"data-provider-accent-color":«props».entry.accentColor,',
  ],
  ReadOnlyThreadTimeline: [
    '(«setup»=o?(0,«jsx».jsx)(«r5»,{snapshot:o}):null,t[12]=o,t[13]=«setup»);let g;return (g=(0,«jsx».jsx)(`div`,{className:`border-b pb-2`,children:(0,«jsx».jsxs)(`div`,{className:«r1»,children:[«label»,«setup»]})',
    '(0,«react».useRef)(«r2»)', '(0,«react».useRef)(«r3»)', 'historyControls:«history»}=e,',
    'let «strip»;t[472]!==«list»||t[473]!==«gutter»||t[474]!==«hit»||t[475]!==«items»||t[476]!==«map»||t[477]!==«leave»||t[478]!==«scroll»?' +
      '(«strip»=«scroll»?(0,«jsx».jsx)(«rail»,{ref:«r4»,scrollNode:«scroll»,items:«items»,hasPersistentGutter:«gutter»,hitStrip:«hit»,stripMap:«map»,onSelect:e=>{«leave»(),«list».current?.scrollToIndex({index:e.rowIndex,' +
      'animated:!window.matchMedia(`(prefers-reduced-motion: reduce)`).matches,viewOffset:24})}}):null,t[472]=«list»,t[473]=«gutter»,',
  ],
  ChatView: [
    '«threadId»=«openThread»?.id??null,«v1»=«hasServer»?Math.max(', '«runtime»=«hasServer»?«v2»:«openThread»?.runtime??null,',
    '«providers»=«visible»((«v3»===void 0?void 0:«v4».get(«v3»))??«v5»,', '«shownEffort»=«openThread»===void 0?null:«v6»(«openThread».modelSelection,',
    'modelLabel:«v7»,effortLabel:«shownEffort»,', 'projectedSubagents:«agents»,', 'childSubagentShells:«shells»,', 'childSubagentShells:«shells»,',
    'runs:«runs»,latestRun:«v8»,announcedRun', '(0,«jsx».jsx)(«icon»,{driverKind:', '(0,«jsx».jsx)(«icon»,{driverKind:', '(0,«react».useRef)(«v9»)',
    '(0,«jsx».jsx)(«context»,{workspace:«w1»,children:(0,«jsx».jsx)(«w2»,{turnNavigationRef:',
    'n.usage?(0,«jsx».jsx)(«usage»,{...e.usage,environmentId:e.environmentId,',
    '=«visible»(«useValue»(«config».providersValueAtom(n))??«none»,o),u=«useSetting»(«showUsed»)',
    'let O=«section»,k;t[6]===s?k=t[7]:(k=s({$_hash:`0538`,$_tree:`Usage limits`})', 'className:`group/details-items`,children:[',
    '=«w3»?(0,«jsx».jsx)(«composer»,{canOperateThread:',
    '{composerDraftTarget:«draftKey»,activeThreadId:«composerThread»,activeThread:«w4»,forceExpandedOnMobile:«w5»,activeProjectId:«composerProject»}=e',
    '(«picked»=«makeSelection»(«w6»,«w7»,«w8»),t[199]=«w6»,t[200]=«w7»,t[201]=«w8»,t[202]=«picked»):«picked»=t[202];let «w9»=«picked»,',
    'className:`tabular-nums`}),(0,«jsx».jsx)(«x1»,{environmentId:e.environmentId,threadId:e.threadId,tasks:e.tasks,turnItems:e.turnItems,lineLabel:t?void 0:«task»?.task.label})',
    '{environmentId:«environment»,routeThreadKey:«route»,currentRouteThreadKeyRef:«routeRef»,activeProject:«project»,isServerThread:«isServer»,isLocalDraftThread:«isDraft»,runtimeMode:«runtimeMode»,' +
      'providerInstanceEntries:«entries»,composerDraftTarget:«draftTarget»,promptRef:«promptRef»,sendQueuesBehindSetup:«queues»,pendingApprovals:«approvals»,setThreadError:«setError»}=e',
    '{selectedProvider:«provider»,selectedModel:«model»,selectedProviderModels:«models»,selectedPromptEffort:«effort»,selectedModelSelection:«selection»}=«x2»',
    '{missingWorktreeBaseBranch:«x3»,baseBranchForWorktree:«baseBranch»,compactBeforeSend:«compact»,turnDispatchMode:«turnMode»}=',
    '{files:«x4»,attachments:«attachments»,threadContexts:«x5»,messageText:«messageText»}=',
    'let{sendInFlight:«sending»}=«x6»,«x7»=(0,«react».useRef)(0),«x8»=(0,«react».useRef)(0),«approvalsRef»=(0,«react».useRef)(«approvals»),',
    'let «targets»=«x2».multipleModelSelections,', 'let «typed»=«x9»?«x9».prompt:«promptRef».current,', 'dispatchMode:«mode»,freshContext:«fresh»!==void 0})',
    'let «needsWorktree»=«baseBranch»!==null;', 'if(«changed»(e,«store».getState().getComposerDraft(«draftTarget»))){', 'if(«changed»(e,«store».getState().getComposerDraft(«draftTarget»))){',
    '«y1»=«y2»(«attachments».map(«y3»)),«messageId»=«uuid»(),«y4»=new Date().toISOString(),«text»=«y5»({provider:«provider»,model:«model»,models:«models»,effort:«effort»,text:«messageText»||',
    'of «checkModels»({selections:«targets»??[],providerInstanceEntries:«entries»,messageText:«messageText»},«translate»))',
    '«newSelection»=«makeSelection»(«selection».instanceId,«model»||', '=await «attempt»(async()=>{let e=await «y6»,t=«y7»().fileBlockReason;',
    '«failure»=null;if(«isServer»){let e=await «y8»({threadId:«thread»,createdAt:', '(`Could not open a fresh composer`)),description:«describe»(t,«translate»)??void 0', 'let e=«cause»(«failure»);',
    'let «send»=«useCommand»(«y9»,«quiet»),«z1»;t[1]===Symbol.for(`react.memo_cache_sentinel`)?(«z1»={reportFailure:!1},t[1]=«z1»):«z1»=t[1];let «z2»=«useCommand»(«commands».uploadFeedback,',
    '=«useAction»(«config».refreshProviders,', 'if(«failure»===null&&«compact»){', 'createThread:{projectId:«project».id,title:«title»,modelSelection:«newSelection»,runtimeMode:«runtimeMode»',
    'm=«send»({environmentId:«environment»,input:{threadId:«thread»,message:{messageId:«messageId»,role:`user`,attachments:',
    'modelSelection:«selection»,titleSeed:«title»,runtimeMode:«runtimeMode»,interactionMode:«z3»,dispatchMode:«turnMode»,',
    '«z4»||(«z5»(e=>e===«z6»?null:e),!«queues»&&«z7»()&&«z8»())},t[27]=«z9»',
    'readPrompt:()=>«readDraft»(n),commitPrompt:e=>{let t=«findDraft»(n);t!==null&&«store».getState().setPrompt(t,e)}',
  ],
};

/** Applies a patch to these places and returns the files by name. `rename` names the variables, as a new T3 build does. */
function patched(patch, { files = places, rename = name => name } = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 't3-router-ui-'));
  const file = name => path.join(root, 'assets', `${name}-a.js`);
  try {
    fs.mkdirSync(path.join(root, 'assets'));
    for (const [name, code] of Object.entries(files)) {
      fs.writeFileSync(file(name), code.join('\n').replace(/«(\w+)»/g, (_, variable) => rename(variable)));
    }
    patch(root);
    return Object.fromEntries(Object.keys(files).map(name => [name, fs.readFileSync(file(name), 'utf8')]));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

module.exports = { places, patched };
