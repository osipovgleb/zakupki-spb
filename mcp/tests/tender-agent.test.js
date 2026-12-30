const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const record={id:'42',task:8,created:true,phase:'queued',revision:1,links:[{project:'zakupki',task:8}]};
const agent={name:'Технолог',revision:3,main:true,model:'chosen',options:{effort:'high',speed:'default'}};

function app({items=[{name:'Главный',revision:1,main:false},agent],native=true,signedIn=true,fail,late}={}){
  const calls=[];
  async function invoke(bridge,{op,data}){
    assert.equal(bridge,'agent_bridge');
    calls.push([op,data]);
    if(op==='status')return {signedIn,models:[{id:'first'},{id:'default',default:true}]};
    if(op==='tender_start_error')return {ok:true};
    assert.equal(op,'start');
    if(fail)throw new Error('Лимит');
    return {thread:'chat-1'};
  }
  const ctx=vm.createContext({el:()=>({prepend(){}}),icon:()=>null,location:{port:'18787'},
    installDataSettings(){},__TAURI__:native?{core:{invoke}}:undefined});
  for(const file of ['agents/assignment.js','agents/research.js','agents/models.js','agents.js']){
    vm.runInContext(readFileSync(resolve(__dirname,'../src',file),'utf8'),ctx);
  }
  const brief=ctx.installAgents({call:async(op,data)=>{
    calls.push([op,data]);
    if(op==='agents')return {items};
    if(op==='agent_get'){
      const selected=items.find(a=>a.name===data.name&&a.revision===data.revision);
      assert.ok(selected?.main);
      return {...selected,prompt:'Уточни фасовку'};
    }
    assert.equal(op,'research_started');
    if(late)throw new Error('Связь потеряна');
    return {...record,phase:'specs',revision:2};
  }});
  return {brief,calls};
}

test('one direct click starts the starred agent with the real task, settings and research plan',async()=>{
  const {brief,calls}=app();
  const result=await brief.startResearch(record);
  assert.deepEqual(calls.map(([op])=>op),['agents','agent_get','start','research_started']);
  const data=calls[2][1];
  assert.equal(data.agent,'Технолог');
  assert.equal(data.revision,3);
  assert.equal(data.model,'chosen');
  assert.deepEqual(data.options,agent.options);
  assert.equal(data.task,8);
  assert.equal(data.full,false);
  assert.match(data.prompt,/Уточни фасовку/);
  assert.match(data.prompt,/"id":"42"/);
  assert.match(data.prompt,/research_update/);
  assert.match(data.prompt,/zakaz-spb-kanban.*zakaz-spb-registry/);
  assert.doesNotMatch(data.prompt,/Карточку пока не меняй/);
  for(const text of [data.prompt,data.request]){
    assert.doesNotMatch(text,/Пиши для владельца|просто и тепло|внимательный коллега|Не участвовать на текущих условиях/);
  }
  assert.equal(calls[3][1].thread,'chat-1');
  assert.equal(calls[3][1].id,record.id);
  assert.equal(result.record.phase,'specs');
});

test('a fresh main agent uses the default Codex model and reports missing login',async()=>{
  const items=[{...agent,model:''}];
  const {brief,calls}=app({items});
  await brief.startResearch(record);
  assert.equal(calls.find(([op])=>op==='start')[1].model,'default');
  const loggedOut=app({items,signedIn:false});
  await assert.rejects(loggedOut.brief.startResearch(record),/Войдите в Codex/);
  assert.ok(!loggedOut.calls.some(([op])=>op==='start'));
});

test('existing research and unavailable assignments never launch a new chat',async()=>{
  const {brief,calls}=app();
  await brief.startResearch({...record,created:false});
  await brief.startResearch({...record,phase:'pricing'});
  await assert.rejects(brief.startResearch({...record,links:[],task:null}),/связь/);
  assert.deepEqual(calls.map(([op])=>op),['tender_start_error']);
  assert.match(calls[0][1].error,/связь/);
  await assert.rejects(app({native:false}).brief.startResearch(record),/Mac/);
  const noStar=app({items:[{...agent,main:false}]});
  await assert.rejects(noStar.brief.startResearch(record),/звёздочкой/);
  assert.deepEqual(noStar.calls.map(([op])=>op),['agents','tender_start_error']);
  assert.match(noStar.calls.at(-1)[1].error,/звёздочкой/);
});

test('a rejected start keeps the queue, a later sync error never resubmits the request',async()=>{
  const early=app({fail:true});
  await assert.rejects(early.brief.startResearch(record),/Лимит/);
  assert.deepEqual(early.calls.map(([op])=>op),['agents','agent_get','start','tender_start_error']);
  assert.deepEqual({...early.calls.at(-1)[1]},{id:'42',revision:1,error:'Лимит'});
  const late=app({late:true});
  const result=await late.brief.startResearch(record);
  assert.match(result.warning,/Чат создан/);
  assert.equal(late.calls.filter(([op])=>op==='start').length,1);
});
