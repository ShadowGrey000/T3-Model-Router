const fs = require('node:fs');
const path = require('node:path');

function patchSubmission(frontend, nightly6627) {
  const pick = (before, after) => nightly6627 ? after : before;
  const assets = path.join(frontend, 'assets');
  const patch = prefix => {
    const files = fs.readdirSync(assets).filter(name => name.startsWith(prefix + '-') && name.endsWith('.js'));
    if (files.length !== 1) throw Error('Expected one ' + prefix);
    const file = path.join(assets, files[0]);
    let source = fs.readFileSync(file, 'utf8');
    return {
      replace(anchor, replacement) {
        if (source.split(anchor).length !== 2) throw Error('Unsupported submission host at ' + anchor);
        source = source.replace(anchor, () => replacement);
      },
      expect(text) {
        if (!source.includes(text)) throw Error('Unsupported submission host at ' + text);
      },
      finish(prefix = '') { fs.writeFileSync(file, prefix + source); },
    };
  };

  const owner = patch('ownerWindow');
  const hooks = pick('confirmSideChatTurn:a(`confirm-side-chat-turn`,NRt),startTurn:a(`start-turn`,ozt),',
    'confirmSideChatTurn:a(`confirm-side-chat-turn`,TBt),startTurn:a(`start-turn`,QBt),');
  // The added commands call these by name. A new build can give the names to other functions.
  owner.expect(pick('yield*mV(e.threadId,{fields:[`runs`]}).pipe(p0(2e3))',
    'yield*$B(e.threadId,{fields:[`runs`]}).pipe(j1(2e3))'));
  owner.expect(pick('function Vqt(e){if(e==null)return!1;let t=oU(e);return t===null?aU(e)===null?e.thread.historyOrigin===',
    'function IYt(e){if(e==null)return!1;let t=KH(e);return t===null?GH(e)===null?e.thread.historyOrigin==='));
  owner.expect(pick('MRt=N(`EnvironmentCommands.dispatchMessage`)(function*(e,t){',
    'wBt=N(`EnvironmentCommands.dispatchMessage`)(function*(e,t){'));
  owner.expect(pick('r=fV(e).pipe(',
    'r=ZB(e).pipe('));
  owner.replace(hooks, hooks + `
routerInspect:a("router-inspect",N("EnvironmentCommands.routerInspect")(function*(e){
  const projection=yield*${pick('mV', '$B')}(e.threadId,{fields:["runs","messages","attempts","providerThreads","providerSessions","turnItems","runtimeRequests"]}).pipe(${pick('p0', 'j1')}(5e3));
  return {...projection,routerCanHandoff:${pick('Vqt', 'IYt')}(projection)};
})),
routerClassify:a("router-classify",N("EnvironmentCommands.routerClassify")(function*(e){
  yield*${pick('fV', 'ZB')}({type:"thread.create",commandId:e.createId,threadId:e.threadId,projectId:e.projectId,
    title:"Router internal: Prompt planning",modelSelection:e.modelSelection,runtimeMode:"approval-required",
    interactionMode:"plan",branch:null,worktreePath:null,createdBy:"user",creationSource:"web"});
  return yield*${pick('MRt', 'wBt')}({type:"message.dispatch",commandId:e.messageId,threadId:e.threadId,messageId:e.messageId,
    text:e.text,attachments:[],createdBy:"user",creationSource:"web",outputSchema:e.outputSchema,
    dispatchMode:{type:"start_immediately"}},true);
})),
`);
  owner.finish();

  const chat = patch('ChatView');
  // These flags moved between builds. Reading the local-draft flag as the
  // server-thread flag tries to inspect a thread before its first send creates it.
  chat.expect(`isServerThread:${pick('_', 'g')},isLocalDraftThread:${pick('v', '_')},`);
  const id = pick('gn=hn(Xt.map(XS)),_n=fn(),vn=new Date().toISOString(),yn=k1(',
    'hn=mn(Zt.map(rC)),gn=Pe(),vn=new Date().toISOString(),yn=t_(');
  chat.replace(id, `${id.split(',yn=')[0]};
let route=null;
try {
if(_t===null && (!/^\\s*\\/(?:compact|clear|new|fork|side|btw|feedback)(?:\\s|$)/i.test(Je) || routerRequested(Je))){
  const draft=${pick('Ho', 'wc')}.getState().getComposerDraft(${pick('P', 'M')});
  ${pick('ct', 'ot')}.current=true;
  const call=async(operation,input)=>{
    const result=await operation({environmentId:r,input});
    if(result._tag==="Failure")throw Error(${pick('fr', 'md')}(${pick('rn', 'G')}(result),n)||"T3 operation could not be confirmed.");
    return result.value;
  };
  route=await routerPrepare({
    id:${pick('_n', 'gn')},environment:r,thread:${pick('qt', 'Jt')},workspace:${pick('p', 'd')}.workspaceRoot,project:${pick('p', 'd')}.id,path:location.pathname,
    existing:${pick('_', 'g')},attachments:${pick('Xt', 'Zt')}.length>0,explicit:routerRequested(Je),sender:Mt,
    prompt:${pick('nn', 'rn')}||"[User attached one or more files without additional text. Respond using the conversation context and the attached files.]",
    unsupported:Kt!==void 0||${pick('je', 'We')}==="steer"||${pick('je', 'We')}==="restart"||pn||${pick('te', 'U')}||${pick('dt', 'ut')}.current.length
      ? "Finish the active turn or pending approval before sending a routed request." : null,
    native:{
      read:threadId=>call(routerRead,{threadId}),
      classify:input=>call(routerClassify,{threadId:input.thread,projectId:input.project,
        createId:${pick('fn', 'Pe')}(),messageId:input.message,modelSelection:input.selection,text:input.text,outputSchema:input.schema}),
      interrupt:threadId=>call(routerInterrupt,{threadId}),
    },
    catalog:projection=>Object.fromEntries(${pick('k', 'O')}.filter(entry=>entry.enabled&&entry.isAvailable&&entry.status==="ready")
      .filter(entry=>{
        const current=projection?.thread.modelSelection?.instanceId??Mt.instanceId;
        return !projection?.runs.length||projection.routerCanHandoff||entry.instanceId===current;
      })
      .map(entry=>[entry.instanceId,entry.models.map(model=>model.slug)])),
    driver:projection=>projection?.runs.length?${pick('k', 'O')}.find(entry=>entry.instanceId===projection.thread.modelSelection?.instanceId)?.driverKind:null,
    selection:(target,attachments,thinking,projection)=>{
      const peer=${pick('k', 'O')}.find(entry=>entry.instanceId===target.providerInstanceId);
      const model=peer?.models?.find(candidate=>candidate.slug===target.model);
      if(!peer?.enabled||!peer.isAvailable||peer.status!=="ready"||!model)return null;
      const sameInstance=target.providerInstanceId===(projection?.thread.modelSelection?.instanceId??Mt.instanceId);
      if(!thinking&&projection?.runs.length&&!sameInstance&&!projection.routerCanHandoff)return null;
      // T3 owns attachment upload and provider handoff. Preserve its native
      // command and let its availability check validate the chosen target.
      const original=target.providerInstanceId===Mt.instanceId&&target.model===Mt.model?Mt.options??[]:[];
      const options=Object.entries(target.options).map(([id,value])=>({id,value}));
      const selection=${pick('_s', 'h')}(target.providerInstanceId,target.model,[
        ...original.filter(option=>!["reasoningEffort","effort","thought_level"].includes(option.id)),...options
      ]);
      const available=${pick('Um', 'sf')}({selections:[selection],providerInstanceEntries:${pick('k', 'O')},messageText:${pick('nn', 'rn')}},n)[0];
      return available&&!available.error?selection:null;
    },
  });
  if(${pick('Qu', 'Zu')}(draft,${pick('Ho', 'wc')}.getState().getComposerDraft(${pick('P', 'M')}))||${pick('o', 'a')}.current!==i){
    await route?.dispose();
    ${pick('Ae', 'ke')}(${pick('qt', 'Jt')},"Draft changed while routing. Review it and send again.");
    return;
  }
} 
} catch(error) {
  ${pick('Ae', 'ke')}(${pick('qt', 'Jt')},error.message||"T3 Model Router is unavailable. Your draft was kept.");
  return;
} finally {
  ${pick('ct', 'ot')}.current=false;
}
try {
const routerPeer=route?${pick('k', 'O')}.find(entry=>entry.instanceId===route.selection.instanceId):null;
const routerPrompt=route?.text??${pick('nn', 'rn')};
let yn=${id.split(',yn=')[1]}`);
  const opts = pick('provider:Ot,model:kt,models:At,effort:jt,text:nn||',
    'provider:Dt,model:Ot,models:At,effort:jt,text:rn||');
  chat.replace(opts, pick('provider:routerPeer?.driverKind??Ot,model:route?.selection.model??kt,models:routerPeer?.models??At,effort:route?route.selection.options?.find(option=>["reasoningEffort","effort","thought_level"].includes(option.id))?.value:jt,text:routerPrompt||',
    'provider:routerPeer?.driverKind??Dt,model:route?.selection.model??Ot,models:routerPeer?.models??At,effort:route?route.selection.options?.find(option=>["reasoningEffort","effort","thought_level"].includes(option.id))?.value:jt,text:routerPrompt||'));

  const api = pick('let qe=_d(Rv,Ke),Je;',
    'let Ge=Sf(Bh,We),Ke;');
  chat.replace(api, pick('let qe=_d(Rv,Ke),routerRead=Zn(Qy.routerInspect,Ke),routerClassify=_d(Qy.routerClassify,Ke),routerInterrupt=_d(Qy.interruptTurn,Ke),Je;',
    'let Ge=Sf(Bh,We),routerRead=Zn(O2.routerInspect,We),routerClassify=Sf(O2.routerClassify,We),routerInterrupt=Sf(O2.interruptTurn,We),Ke;'));
  const compact = pick('if(Fn===null&&un){',
    'if(In===null&&un){');
  chat.replace(compact, pick('if(Fn===null&&un&&!route){',
    'if(In===null&&un&&!route){'));
  // The main composer owns its draft in T3's store. Expose a narrow text-only
  // accessor so the enhancement button can replace wording without touching uploads.
  chat.replace('Io;t[220]===Symbol.for(`react.memo_cache_sentinel`)', `Io;
window.__routerDrafts ??= [];
window.__routerDrafts = window.__routerDrafts.filter(entry=>entry.key!==i).slice(-20);
window.__routerDrafts.push({key:i,thread:${pick('b', 'C')},project:${pick('ae', 'se')},...routerDraftIo(i)});
t[220]===Symbol.for(\`react.memo_cache_sentinel\`)`);
  // Module scope: Dc, Da and Ho are shadowed inside the composer component.
  chat.replace(pick('function FM(e){', 'function BM(e){'), `function routerDraftIo(n){return{read:()=>${pick('Dc', 'Os')}(n),replace:text=>{
  const target=${pick('Da', 'Kl')}(n);
  if(target===null)throw Error("The chat draft is no longer available.");
  ${pick('Ho', 'wc')}.getState().setPrompt(target,text);
}}}
function ${pick('FM', 'BM')}(e){`);
  const newThread = pick('createThread:{projectId:p.id,title:Nn,modelSelection:Pn,runtimeMode:S',
    'createThread:{projectId:d.id,title:Pn,modelSelection:Fn,runtimeMode:x');
  chat.replace(newThread, pick('createThread:{projectId:p.id,title:Nn,modelSelection:route?.selection??Pn,runtimeMode:S',
    'createThread:{projectId:d.id,title:Pn,modelSelection:route?.selection??Fn,runtimeMode:x'));
  const send = pick('m=qe({environmentId:r,input:{threadId:qt,message:{messageId:_n,',
    'm=Ge({environmentId:r,input:{threadId:Jt,message:{messageId:gn,');
  chat.replace(send, pick('m=(route?command=>Ps(()=>route.send(qe,command)).then(result=>result._tag==="Success"?result.value:result):qe)({environmentId:r,input:{threadId:qt,message:{messageId:_n,',
    'm=(route?command=>vr(()=>route.send(Ge,command)).then(result=>result._tag==="Success"?result.value:result):Ge)({environmentId:r,input:{threadId:Jt,message:{messageId:gn,'));
  const config = pick('modelSelection:Mt,titleSeed:Nn,runtimeMode:S,interactionMode:Yr,dispatchMode:dn,',
    'modelSelection:Mt,titleSeed:Pn,runtimeMode:x,interactionMode:bu,dispatchMode:dn,');
  chat.replace(config, pick('modelSelection:route?.selection??Mt,...route?{}:{titleSeed:Nn},runtimeMode:S,interactionMode:Yr,dispatchMode:dn,',
    'modelSelection:route?.selection??Mt,...route?{}:{titleSeed:Pn},runtimeMode:x,interactionMode:bu,dispatchMode:dn,'));
  const end = pick('zn||(we(e=>e===d?null:e),!te&&Ze()&&xe())},t[23]=Pe',
    'Bn||(J(e=>e===l?null:e),!U&&Xe()&&xe())},t[27]=Me');
  chat.replace(end, pick('zn||(we(e=>e===d?null:e),!te&&Ze()&&xe())}finally{await route?.dispose()}},t[23]=Pe',
    'Bn||(J(e=>e===l?null:e),!U&&Xe()&&xe())}finally{await route?.dispose()}},t[27]=Me'));
  chat.finish('import {routerPrepare,requestedRouter as routerRequested} from "/router-submission.mjs";\n');
}

module.exports = { patchSubmission };
