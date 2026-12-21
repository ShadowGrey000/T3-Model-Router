const fs = require('node:fs');
const path = require('node:path');

function patchSubmission(frontend) {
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
  const hooks = 'confirmSideChatTurn:a(`confirm-side-chat-turn`,NRt),startTurn:a(`start-turn`,ozt),';
  // The added commands call these by name. A new build can give the names to other functions.
  owner.expect('yield*mV(e.threadId,{fields:[`runs`]}).pipe(p0(2e3))');
  owner.expect('function Vqt(e){if(e==null)return!1;let t=oU(e);return t===null?aU(e)===null?e.thread.historyOrigin===');
  owner.expect('MRt=N(`EnvironmentCommands.dispatchMessage`)(function*(e,t){');
  owner.expect('r=fV(e).pipe(');
  owner.replace(hooks, hooks + `
routerInspect:a("router-inspect",N("EnvironmentCommands.routerInspect")(function*(e){
  const projection=yield*mV(e.threadId,{fields:["runs","messages","attempts","providerThreads","providerSessions","turnItems","runtimeRequests"]}).pipe(p0(5e3));
  return {...projection,routerCanHandoff:Vqt(projection)};
})),
routerClassify:a("router-classify",N("EnvironmentCommands.routerClassify")(function*(e){
  yield*fV({type:"thread.create",commandId:e.createId,threadId:e.threadId,projectId:e.projectId,
    title:"Router internal: Prompt planning",modelSelection:e.modelSelection,runtimeMode:"approval-required",
    interactionMode:"plan",branch:null,worktreePath:null,createdBy:"user",creationSource:"web"});
  return yield*MRt({type:"message.dispatch",commandId:e.messageId,threadId:e.threadId,messageId:e.messageId,
    text:e.text,attachments:[],createdBy:"user",creationSource:"web",outputSchema:e.outputSchema,
    dispatchMode:{type:"start_immediately"}},true);
})),
`);
  owner.finish();

  const chat = patch('ChatView');
  const id = 'gn=hn(Xt.map(XS)),_n=fn(),vn=new Date().toISOString(),yn=k1(';
  chat.replace(id, `gn=hn(Xt.map(XS)),_n=fn(),vn=new Date().toISOString();
let route=null;
try {
if(_t===null && (!/^\\s*\\/(?:compact|clear|new|fork|side|btw|feedback)(?:\\s|$)/i.test(Je) || routerRequested(Je))){
  const draft=Ho.getState().getComposerDraft(P);
  ct.current=true;
  const call=async(operation,input)=>{
    const result=await operation({environmentId:r,input});
    if(result._tag==="Failure")throw Error(fr(rn(result),n)||"T3 operation could not be confirmed.");
    return result.value;
  };
  route=await routerPrepare({
    id:_n,environment:r,thread:qt,workspace:p.workspaceRoot,project:p.id,path:location.pathname,
    existing:_,attachments:Xt.length>0,explicit:routerRequested(Je),sender:Mt,
    prompt:nn||"[User attached one or more files without additional text. Respond using the conversation context and the attached files.]",
    unsupported:Kt!==void 0||je==="steer"||je==="restart"||pn||te||dt.current.length
      ? "Finish the active turn or pending approval before sending a routed request." : null,
    native:{
      read:threadId=>call(routerRead,{threadId}),
      classify:input=>call(routerClassify,{threadId:input.thread,projectId:input.project,
        createId:fn(),messageId:input.message,modelSelection:input.selection,text:input.text,outputSchema:input.schema}),
      interrupt:threadId=>call(routerInterrupt,{threadId}),
    },
    catalog:projection=>Object.fromEntries(k.filter(entry=>entry.enabled&&entry.isAvailable&&entry.status==="ready")
      .filter(entry=>{
        const current=projection?.thread.modelSelection?.instanceId??Mt.instanceId;
        return !projection?.runs.length||projection.routerCanHandoff||entry.instanceId===current;
      })
      .map(entry=>[entry.instanceId,entry.models.map(model=>model.slug)])),
    driver:projection=>projection?.runs.length?k.find(entry=>entry.instanceId===projection.thread.modelSelection?.instanceId)?.driverKind:null,
    selection:(target,attachments,thinking,projection)=>{
      const peer=k.find(entry=>entry.instanceId===target.providerInstanceId);
      const model=peer?.models?.find(candidate=>candidate.slug===target.model);
      if(!peer?.enabled||!peer.isAvailable||peer.status!=="ready"||!model)return null;
      const sameInstance=target.providerInstanceId===(projection?.thread.modelSelection?.instanceId??Mt.instanceId);
      if(!thinking&&projection?.runs.length&&!sameInstance&&!projection.routerCanHandoff)return null;
      // T3 owns attachment upload and provider handoff. Preserve its native
      // command and let its availability check validate the chosen target.
      const original=target.providerInstanceId===Mt.instanceId&&target.model===Mt.model?Mt.options??[]:[];
      const options=Object.entries(target.options).map(([id,value])=>({id,value}));
      const selection=_s(target.providerInstanceId,target.model,[
        ...original.filter(option=>!["reasoningEffort","effort","thought_level"].includes(option.id)),...options
      ]);
      const available=Um({selections:[selection],providerInstanceEntries:k,messageText:nn},n)[0];
      return available&&!available.error?selection:null;
    },
  });
  if(Qu(draft,Ho.getState().getComposerDraft(P))||o.current!==i){
    await route?.dispose();
    Ae(qt,"Draft changed while routing. Review it and send again.");
    return;
  }
} 
} catch(error) {
  Ae(qt,error.message||"T3 Model Router is unavailable. Your draft was kept.");
  return;
} finally {
  ct.current=false;
}
try {
const routerPeer=route?k.find(entry=>entry.instanceId===route.selection.instanceId):null;
const routerPrompt=route?.text??nn;
let yn=k1(`);
  const opts = 'provider:Ot,model:kt,models:At,effort:jt,text:nn||';
  chat.replace(opts, 'provider:routerPeer?.driverKind??Ot,model:route?.selection.model??kt,models:routerPeer?.models??At,effort:route?route.selection.options?.find(option=>["reasoningEffort","effort","thought_level"].includes(option.id))?.value:jt,text:routerPrompt||');

  const api = 'let qe=_d(Rv,Ke),Je;';
  chat.replace(api, 'let qe=_d(Rv,Ke),routerRead=Zn(Qy.routerInspect,Ke),routerClassify=_d(Qy.routerClassify,Ke),routerInterrupt=_d(Qy.interruptTurn,Ke),Je;');
  const compact = 'if(Fn===null&&un){';
  chat.replace(compact, 'if(Fn===null&&un&&!route){');
  // The main composer owns its draft in T3's store. Expose a narrow text-only
  // accessor so the enhancement button can replace wording without touching uploads.
  chat.replace('Io;t[220]===Symbol.for(`react.memo_cache_sentinel`)', `Io;
window.__routerDrafts ??= [];
window.__routerDrafts = window.__routerDrafts.filter(entry=>entry.key!==i).slice(-20);
window.__routerDrafts.push({key:i,thread:b,project:ae,...routerDraftIo(i)});
t[220]===Symbol.for(\`react.memo_cache_sentinel\`)`);
  // Module scope: Dc, Da and Ho are shadowed inside the composer component.
  chat.replace('function FM(e){', `function routerDraftIo(n){return{read:()=>Dc(n),replace:text=>{
  const target=Da(n);
  if(target===null)throw Error("The chat draft is no longer available.");
  Ho.getState().setPrompt(target,text);
}}}
function FM(e){`);
  const newThread = 'createThread:{projectId:p.id,title:Nn,modelSelection:Pn,runtimeMode:S';
  chat.replace(newThread, 'createThread:{projectId:p.id,title:Nn,modelSelection:route?.selection??Pn,runtimeMode:S');
  const send = 'm=qe({environmentId:r,input:{threadId:qt,message:{messageId:_n,';
  chat.replace(send, 'm=(route?command=>Ps(()=>route.send(qe,command)).then(result=>result._tag==="Success"?result.value:result):qe)({environmentId:r,input:{threadId:qt,message:{messageId:_n,');
  const config = 'modelSelection:Mt,titleSeed:Nn,runtimeMode:S,interactionMode:Yr,dispatchMode:dn,';
  chat.replace(config, 'modelSelection:route?.selection??Mt,...route?{}:{titleSeed:Nn},runtimeMode:S,interactionMode:Yr,dispatchMode:dn,');
  const end = 'zn||(we(e=>e===d?null:e),!te&&Ze()&&xe())},t[23]=Pe';
  chat.replace(end, 'zn||(we(e=>e===d?null:e),!te&&Ze()&&xe())}finally{await route?.dispose()}},t[23]=Pe');
  chat.finish('import {routerPrepare,requestedRouter as routerRequested} from "/router-submission.mjs";\n');
}

module.exports = { patchSubmission };
