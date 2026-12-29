const { openAsset } = require('./names.cjs');

// Adds the commands that read a chat and ask a model for a plan. They use the same
// functions as T3's own sends.
function patchCommands(frontend) {
  const owner = openAsset(frontend, 'ownerWindow');
  const n = owner.names;
  const commands = owner.find('startTurn:«command»(`start-turn`,«_start»),');
  owner.find('yield*«readThread»(«_e».threadId,{fields:[`runs`]}).pipe(«timeout»(2e3))');
  owner.find('function «canHandoff»(«_e»){if(«_e»==null)return!1;let «_t»=«_a»(«_e»);return «_t»===null?«_b»(«_e»)===null?«_e».thread.historyOrigin===');
  owner.find('«sendMessage»=«effect»(`EnvironmentCommands.dispatchMessage`)(function*(«_e»,«_t»){let «_n»=yield*«_x»,«_r»=«dispatch»(«_e»).pipe(');
  owner.replace(commands, commands + `
routerInspect:${n.command}("router-inspect",${n.effect}("EnvironmentCommands.routerInspect")(function*(routerInput){
  const projection=yield*${n.readThread}(routerInput.threadId,{fields:["runs","messages","attempts","providerThreads","providerSessions","turnItems","runtimeRequests"]}).pipe(${n.timeout}(5e3));
  return {...projection,routerCanHandoff:${n.canHandoff}(projection)};
})),
routerClassify:${n.command}("router-classify",${n.effect}("EnvironmentCommands.routerClassify")(function*(routerInput){
  yield*${n.dispatch}({type:"thread.create",commandId:routerInput.createId,threadId:routerInput.threadId,projectId:routerInput.projectId,
    title:"Router internal: Prompt planning",modelSelection:routerInput.modelSelection,runtimeMode:"approval-required",
    interactionMode:"default",branch:null,worktreePath:null,createdBy:"user",creationSource:"web"});
  return yield*${n.sendMessage}({type:"message.dispatch",commandId:routerInput.messageId,threadId:routerInput.threadId,messageId:routerInput.messageId,
    text:routerInput.text,attachments:[],createdBy:"user",creationSource:"web",outputSchema:routerInput.outputSchema,
    dispatchMode:{type:"start_immediately"}},true);
})),
routerArchive:${n.command}("router-archive",${n.effect}("EnvironmentCommands.routerArchive")(function*(routerInput){
  return yield*${n.dispatch}({type:"thread.archive",commandId:routerInput.commandId,threadId:routerInput.threadId});
})),
`);
  owner.save();
}

function patchRouting(frontend) {
  patchCommands(frontend);
  const chat = openAsset(frontend, 'ChatView');
  const { names: n, find, enter, unpack, replace } = chat;

  // What the send function gets, and what it works out before it sends.
  // The server-thread and local-draft flags are both needed: reading one as the other
  // tries to inspect a thread before its first send creates it.
  unpack({
    environmentId: 'environment', routeThreadKey: 'route', currentRouteThreadKeyRef: 'routeRef', activeProject: 'project',
    isServerThread: 'isServer', isLocalDraftThread: 'isDraft', providerInstanceEntries: 'entries',
    composerDraftTarget: 'draftTarget', promptRef: 'promptRef', sendQueuesBehindSetup: 'queues', pendingApprovals: 'approvals',
    setThreadError: 'setError',
  });
  find('let{sendInFlight:«sending»}=«_t»,«...»«approvalsRef»=(0,«react».useRef)(«approvals»)');
  // The commands of the send function. T3's own send is the pattern for ours.
  const hooks = find('let «send»=«useCommand»(«_b»,«quiet»),«...»let «_u»=«useCommand»(«commands».uploadFeedback,');
  find('=«useAction»(«config».refreshProviders,');
  replace(hooks, hooks.replace('),', () => `),routerRead=${n.useAction}(${n.commands}.routerInspect,${n.quiet}),` +
    `routerClassify=${n.useCommand}(${n.commands}.routerClassify,${n.quiet}),` +
    `routerArchive=${n.useCommand}(${n.commands}.routerArchive,${n.quiet}),` +
    `routerInterrupt=${n.useCommand}(${n.commands}.interruptTurn,${n.quiet}),`));

  enter('let «_typed»=«_f»?«_f».prompt:«_p».current,', 'routerRead,routerClassify,routerArchive,routerInterrupt');
  unpack({
    selectedProvider: 'provider', selectedModel: 'model', selectedProviderModels: 'models', selectedPromptEffort: 'effort',
    selectedModelSelection: 'selection',
  });
  unpack({ baseBranchForWorktree: 'baseBranch', compactBeforeSend: 'compact' });
  unpack({ attachments: 'attachments', messageText: 'messageText', threadContexts: '_threads' });
  find('let «targets»=«_c».multipleModelSelections,');
  find('let «typed»=«_f»?«_f».prompt:«promptRef».current,');
  find('dispatchMode:«mode»,freshContext:«fresh»!==void 0})');
  find('let «needsWorktree»=«baseBranch»!==null;');
  find('if(«changed»(«_e»,«store».getState().getComposerDraft(«draftTarget»))){', { repeated: true });
  const prepared = find('«_context»=«_c»(«attachments».map(«_r»)),«messageId»=«uuid»(),«_d»=new Date().toISOString(),«text»=«_n»({provider:«provider»,model:«model»,models:«models»,effort:«effort»,text:«messageText»||');
  find('of «checkModels»({selections:«targets»??[],providerInstanceEntries:«entries»,messageText:«messageText»},«translate»))');
  find('«newSelection»=«makeSelection»(«selection».instanceId,«model»||');
  find('=await «attempt»(async()=>{let «_e»=await «_c»,«_t»=«_m»().fileBlockReason;');
  find('«failure»=null;if(«isServer»){let «_e»=await «_p»({threadId:«thread»,createdAt:');
  find('(`Could not open a fresh composer`)),description:«describe»(«_e»,«translate»)??void 0');
  find('let «_e»=«cause»(«failure»);', { repeated: true });

  const send = find('«_m»=«send»({environmentId:«environment»,input:{threadId:«thread»,message:{messageId:«messageId»,role:`user`,attachments:');

  const [head, tail] = prepared.split(`,${n.text}=`);
  const values = `provider:${n.provider},model:${n.model},models:${n.models},effort:${n.effort},text:${n.messageText}||`;
  replace(prepared, `${head};
let route=null;
try {
if(${n.targets}===null && (!/^\\s*\\/(?:compact|clear|new|fork|side|btw|feedback)(?:\\s|$)/i.test(${n.typed}) || routerRequested(${n.typed}))){
  const draft=${n.store}.getState().getComposerDraft(${n.draftTarget});
  ${n.sending}.current=true;
  const call=async(operation,input)=>{
    const result=await operation({environmentId:${n.environment},input});
    if(result._tag==="Failure")throw Error(${n.describe}(${n.cause}(result),${n.translate})||"T3 operation could not be confirmed.");
    return result.value;
  };
  route=await routerPrepare({
    id:${n.messageId},environment:${n.environment},thread:${n.thread},draft:typeof ${n.draftTarget}==="string"?${n.draftTarget}:null,workspace:${n.project}.workspaceRoot,project:${n.project}.id,path:location.pathname,
    existing:${n.isServer},attachments:${n.attachments}.length>0,explicit:routerRequested(${n.typed}),sender:${n.selection},
    prompt:${n.messageText}||"[User attached one or more files without additional text. Respond using the conversation context and the attached files.]",
    unsupported:${n.fresh}!==void 0||${n.mode}==="steer"||${n.mode}==="restart"||${n.needsWorktree}||${n.queues}||${n.approvalsRef}.current.length
      ? "Finish the active turn or pending approval before sending a routed request." : null,
    native:{
      read:threadId=>call(routerRead,{threadId}),
      classify:input=>call(routerClassify,{threadId:input.thread,projectId:input.project,
        createId:${n.uuid}(),messageId:input.message,modelSelection:input.selection,text:input.text,outputSchema:input.schema}),
      archive:threadId=>call(routerArchive,{threadId,commandId:${n.uuid}()}),
      interrupt:threadId=>call(routerInterrupt,{threadId}),
    },
    catalog:projection=>Object.fromEntries(${n.entries}.filter(entry=>entry.enabled&&entry.isAvailable&&entry.status==="ready")
      .filter(entry=>{
        const current=projection?.thread.modelSelection?.instanceId??${n.selection}.instanceId;
        return !projection?.runs.length||projection.routerCanHandoff||entry.instanceId===current;
      })
      .map(entry=>[entry.instanceId,entry.models.map(model=>model.slug)])),
    driver:projection=>projection?.runs.length?${n.entries}.find(entry=>entry.instanceId===projection.thread.modelSelection?.instanceId)?.driverKind:null,
    selection:(target,attachments,thinking,projection)=>{
      const peer=${n.entries}.find(entry=>entry.instanceId===target.providerInstanceId);
      const model=peer?.models?.find(candidate=>candidate.slug===target.model);
      if(!peer?.enabled||!peer.isAvailable||peer.status!=="ready"||!model)return null;
      const sameInstance=target.providerInstanceId===(projection?.thread.modelSelection?.instanceId??${n.selection}.instanceId);
      if(!thinking&&projection?.runs.length&&!sameInstance&&!projection.routerCanHandoff)return null;
      // T3 owns attachment upload and provider handoff. Preserve its native
      // command and let its availability check validate the chosen target.
      const original=target.providerInstanceId===${n.selection}.instanceId&&target.model===${n.selection}.model?${n.selection}.options??[]:[];
      const options=Object.entries(target.options).map(([id,value])=>({id,value}));
      const selection=${n.makeSelection}(target.providerInstanceId,target.model,[
        ...original.filter(option=>!["reasoningEffort","effort","thought_level"].includes(option.id)),...options
      ]);
      const available=${n.checkModels}({selections:[selection],providerInstanceEntries:${n.entries},messageText:${n.messageText}},${n.translate})[0];
      return available&&!available.error?selection:null;
    },
  });
  if(${n.changed}(draft,${n.store}.getState().getComposerDraft(${n.draftTarget}))||${n.routeRef}.current!==${n.route}){
    await route?.dispose();
    ${n.setError}(${n.thread},"Draft changed while routing. Review it and send again.");
    return;
  }
} 
} catch(error) {
  ${n.setError}(${n.thread},error.message||"T3 Model Router is unavailable. Your draft was kept.");
  return;
} finally {
  ${n.sending}.current=false;
}
try {
const routerPeer=route?${n.entries}.find(entry=>entry.instanceId===route.selection.instanceId):null;
const routerPrompt=route?.text??${n.messageText};
let ${n.text}=${tail.replace(values, () => `provider:routerPeer?.driverKind??${n.provider},model:route?.selection.model??${n.model},` +
    `models:routerPeer?.models??${n.models},effort:route?route.selection.options?.find(option=>["reasoningEffort","effort","thought_level"].includes(option.id))?.value:${n.effort},text:routerPrompt||`)}`);

  const compact = find('if(«failure»===null&&«compact»){');
  replace(compact, compact.replace('){', '&&!route){'));
  const newThread = find('createThread:{projectId:«project».id,title:«title»,modelSelection:«newSelection»,');
  replace(newThread, newThread.replace('modelSelection:', 'modelSelection:route?.selection??'));
  replace(send, send.replace(`=${n.send}(`, () =>
    `=(route?command=>${n.attempt}(()=>route.send(${n.send},command)).then(result=>result._tag==="Success"?result.value:result):${n.send})(`));
  const config = find('modelSelection:«selection»,titleSeed:«title»,');
  replace(config, config.replace('modelSelection:', 'modelSelection:route?.selection??')
    .replace(`titleSeed:${n.title},`, () => `...route?{}:{titleSeed:${n.title}},`));
  const end = find('«_x»||(«_s»(«_e»=>«_e»===«_d»?null:«_e»),!«queues»&&«_i»()&&«_r»())}');
  replace(end, end.replace('())}', '())}finally{await route?.dispose()}}'));
  chat.prepend('import {routerPrepare,requestedRouter as routerRequested} from "/router-submission.mjs";\n');
  chat.save();
}

function patchDraft(frontend) {
  const chat = openAsset(frontend, 'ChatView');
  const { names: n, find, unpack, replace } = chat;
  // The main composer owns its draft in T3's store. Expose a narrow text-only
  // accessor so the enhancement button can replace wording without touching uploads.
  unpack({ forceExpandedOnMobile: '_mobile', composerDraftTarget: 'draftKey', activeThreadId: 'composerThread', activeProjectId: 'composerProject' });
  find('readPrompt:()=>«readDraft»(«_n»),commitPrompt:«_e»=>{let «_t»=«findDraft»(«_n»);«_t»!==null&&«store».getState().setPrompt(«_t»,«_e»)}');
  const composer = find('«_o»=«_m».modelOptionsForDispatch,«_k»;«...»(«_k»=«makeSelection»(«_j»,«_i»,«_o»),«_c»[«#»]=«_j»,«_c»[«#»]=«_i»,«_c»[«#»]=«_o»,«_c»[«#»]=«_k»):«_k»=«_c»[«#»];');
  replace(composer, composer + `routerTrackDraft(${n.draftKey},${n.composerThread},${n.composerProject});`);
  chat.append(`
function routerTrackDraft(draftKey,thread,project){
  const others=(window.__routerDrafts??[]).filter(entry=>entry.key!==draftKey).slice(-20);
  window.__routerDrafts=[...others,{key:draftKey,thread,project,read:()=>${n.readDraft}(draftKey),replace:text=>{
    const target=${n.findDraft}(draftKey);
    if(target===null)throw Error("The chat draft is no longer available.");
    ${n.store}.getState().setPrompt(target,text);
  }}];
}
`);
  chat.save();
}

module.exports = { patchRouting, patchDraft };
