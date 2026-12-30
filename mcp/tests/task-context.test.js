const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');

function el(tag,attrs,...kids){
  const children=kids.filter(x=>x!=null);
  return {...attrs,tag,children,isConnected:true,querySelector(tag){return children.find(c=>c.tag===tag)||children.some(c=>c.querySelector?.(tag));},append(...nodes){children.push(...nodes);},
    get childElementCount(){return children.length;},
    get textContent(){return children.map(x=>x.textContent??x).join(' ');}};
}
const ctx=vm.createContext({el,ZakazLocale:{fullTime:value=>value}});
for(const file of ['purchase-fields','task-context']){
  vm.runInContext(readFileSync(resolve(__dirname,'../src/'+file+'.js'),'utf8'),ctx);
}
const {taskHeadline,studyContributors,taskEstimate,taskContext}=ctx;
const history=[{actor:{kind:'agent',name:'Главный'},phase:'pricing',delegate_to:'Закупщик',next_action:'Проверьте три позиции'}];

test('owner notes stay intact, older agent requests separate the action from diagnostic text',()=>{
  const text='Удалось ли вручную оформить отказ по № 4? Автоматическое действие недоступно.';
  assert.equal(taskHeadline({text}),text);
  assert.match(taskHeadline({task_key:'manual-decline-4',text}),/^Проверьте расчёт/);
  assert.equal(taskHeadline({key:'other',text:'До 20:00 мск 02.02.2027 оформите в Исследованиях отказ по № 5.',archived:1}),'Вопрос об отказе от участия');
  assert.equal(taskHeadline({task_key:'time',text:'Уточните срок. В документах две даты.'}),'Уточните срок.');
});

test('delegating a job and receiving a result are distinct, even for old threads',()=>{
  const people=studyContributors({history});
  assert.equal(people.length,2);
  assert.equal(people[1].name,'Закупщик');
  assert.equal(people[1].role,'Поручен поиск цен');
  for(const [status,description] of [['returned','передал результат'],['failed','не завершил проверку'],['started','получил задание'],['replied','ответил в чате']]){
    const rows=studyContributors({history,specialists:[{name:'Закупщик',status}]});
    assert.equal(rows.length,2);
    assert.equal(rows[1].role,'Поиск цен · '+description);
    assert.equal(rows[1].assignment,history[0].next_action);
  }
});

test('a new assignment cannot inherit success from an earlier chat',()=>{
  const old={name:'Закупщик',status:'returned',thread:'first',recorded_at:'2026-01-01T13:00:00Z'};
  const current={...history[0],recorded_at:'2026-01-02T13:00:00Z'};
  const work=studyContributors({history:[current],specialists:[old]})[1];
  assert.equal(work.role,'Поручен поиск цен');
  assert.equal(work.thread,undefined);
  let opened;
  const list=ctx.contributionList({history,specialists:[old]},()=>null,id=>opened=id);
  list.children.at(-1).children.at(-1).onclick();
  assert.equal(opened,'first');
});

test('estimates show the loss in rubles and mark incomplete arithmetic separately',()=>{
  const estimate={bid_kopecks:20000,cost_kopecks:24055,total:3,priced:3,overhead_included:true};
  assert.match(taskEstimate({estimate}).textContent,/Прогноз убытка 40,55/);
  assert.match(taskEstimate({estimate:{...estimate,priced:1}}).textContent,/Разница пока -40,55/);
  assert.equal(taskEstimate({estimate:{cost_kopecks:10}}),null);
});

test('archived task keeps the original and links to the actual tender, quotes and chat',async()=>{
  const clicks=[];
  const r={history,links:[{task:24}],title:'Товары',related_purchases:[{plan:{status:'cancelled'},price_kopecks:150}]};
  const n={task_key:'check',tender_id:'42',archived:1,blocking:true,text:'Уточните дату. Есть расхождения.',reason:'В договоре две даты.'};
  const box=taskContext(n,{call:async(_,args)=>{assert.equal(args.id,'42');return r;},
    brief:{portrait:()=>null,openTaskChat(){}},openTender:async(...args)=>clicks.push(args)});
  await new Promise(resolve=>setImmediate(resolve));
  assert.match(box.textContent,/действий не требуется/);
  assert.doesNotMatch(box.textContent,/ждёт ответа/);
  assert.ok(box.textContent.includes(n.text));
  assert.ok(box.textContent.includes(n.reason));
  assert.match(box.textContent,/Цены · 1 из 1/);
  for(const button of box.children.find(e=>e.class==='team-line').children)await button.onclick();
  assert.deepEqual(clicks,[['42','card'],['42','purchases'],['42','chat']]);
});
