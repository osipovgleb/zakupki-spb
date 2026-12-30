const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm');
const source=require('node:fs').readFileSync(require('node:path').resolve(__dirname,'../src/agents.js'),'utf8');

test('archive waits for the worker, preserves drafts and follows the new thread only on send',async()=>{
  const calls=[];
  let running=true,archived=false,composer,archive,continuation;
  const el=(tag,attrs,...children)=>({
    ...attrs,tag,children,isConnected:true,dataset:{},scrollHeight:0,
    setAttribute(k,v){this[k]=v;},append(...items){this.children.push(...items);},
    replaceChildren(...items){this.children=items;},prepend(...items){this.children.unshift(...items);}
  });
  const ctx=vm.createContext({
    el,icon:()=>'',installDataSettings(){},agentModels:()=>({describe:()=>''}),
    setTimeout(){},clearTimeout(){},composerIcon(node){archive=node;},
    chatComposer(options){composer=options;return {node:el('div'),sync(){},locked:()=>false};},
    __TAURI__:{core:{invoke:async(_,{op,data})=>{
      calls.push(op);
      if(op==='archive_chat')archived=true;
      if(op==='show')return {messages:[],running,archived_at:archived?'today':null};
      if(op==='send')return {thread:'next',partialHistory:true};
      return {signedIn:true};
    }}}
  });
  vm.runInContext(source,ctx);
  const dialog={open:true,close(){this.open=false;}};
  const brief=ctx.installAgents({body:el('div'),dialog,open(){}});
  const refresh=brief.conversation({thread:'first',task:6,agent:'Главный'});
  const done=()=>new Promise(resolve=>setImmediate(resolve));
  await done();
  assert.ok(archive.disabled);
  await archive.onclick();
  assert.ok(!calls.includes('archive_chat'));
  running=false;
  await refresh();
  composer.input.value='Что изменилось?';
  await archive.onclick();
  await done();
  assert.ok(archive.hidden);
  assert.equal(composer.input.value,'Что изменилось?');
  assert.ok(!calls.includes('send'));
  brief.openTaskChat=(id,session)=>{continuation=session;};
  await composer.submit('send');
  assert.equal(continuation.thread,'next');
  assert.equal(continuation.previous,'first');
  assert.equal(continuation.partialHistory,true);
  assert.equal(composer.input.value,'');
});
