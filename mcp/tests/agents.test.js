const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const ctx=vm.createContext({});
for(const file of ['work.js','agents.js']){
  vm.runInContext(readFileSync(resolve(__dirname,'../src',file),'utf8'),ctx);
}
test('one purchase across projects, with live chat and a separate standalone job',()=>{
  const links=[{task:8,project:'other',id:'2',profile:'p'},{task:3,project:'zakupki',id:'2',profile:'p'}];
  const data={tasks:[{id:8,title:'A',status:'done'},{id:3,title:'B',status:'todo'}],links,moves:[],
    research:[{links,title:'Лот',id:'2',profile:'p',phase:'pricing'}],chats:[
      {task:3,phase:'ready',thread:'x'},{task:8,phase:'working',thread:'y'},{thread:'z',subject:'Самостоятельная задача',phase:'error'}]};
  const rows=ctx.workItems(data);
  assert.equal(rows.length,2);
  assert.equal(rows[0].task,3);
  assert.equal(rows[0].chat.thread,'y');
  assert.equal(rows[0].state,'working');
  assert.equal(rows[1].state,'error');
  data.chats.splice(1,1);
  assert.equal(ctx.workItems(data)[0].state,'question');
  data.research[0].phase='ready';
  assert.equal(ctx.workItems(data)[0].state,'ready');
  data.moves.push({key:'purchase:p:2',state:'pass',revision:1});
  assert.equal(ctx.workItems(data)[0].state,'pass');
  assert.equal(data.tasks[1].status,'todo');
});
test('only explicit decisions can decline participation, old manual moves yield to new turns',()=>{
  const data={tasks:[{id:4,title:'Лот',status:'todo'}],links:[],moves:[],research:[],chats:[]};
  assert.equal(ctx.workItems(data)[0].state,'draft');
  data.moves.push({key:'task:4',state:'question',revision:1,changed:'2026-01-01'});
  assert.equal(ctx.workItems(data)[0].state,'question');
  data.chats.push({task:4,thread:'p',updated_at:'2026-01-02',phase:'working'});
  assert.equal(ctx.workItems(data)[0].state,'working');
});
test('agent assignment includes chosen documents and respects capability preferences',()=>{
  const agent={name:'Логист',prompt:'Сверь даты',skills:[{name:'Адрес',instructions:'Сверь район'}],knowledge:'Работаем по будням.'};
  const args={agent,task:3,request:'Посчитай',files:[],server:'zakaz-spb'};
  const auto=ctx.assignment(args);
  for(const part of ['Сверь район','Работаем по будням','Сам решай','№3','без явного выбора'])assert.ok(auto.includes(part));
  agent.options={web:false,shell:false,subagents:false};
  const solo=ctx.assignment(args);
  for(const part of ['Не запускай субагентов','Не используй терминал','Не ищи во внешнем вебе'])assert.ok(solo.includes(part));
});
test('public contract and annexes are independent of the supplier file selection',()=>{
  const agent={name:'Проверка',prompt:'Проверь условия',skills:[]};
  const args={agent,task:4,plan:'Продолжай исследование',request:'Проверь сроки',server:'zakaz-spb'};
  const upload={name:'Проект договора.docx',url:'http://127.0.0.1:18787/contracts/file/3?profile=p&id=42'};
  for(const files of [[],[upload]]){
    const prompt=ctx.assignment({...args,files});
    assert.match(prompt,/detail_cached.*detail\.files/);
    assert.match(prompt,/проект договора.*приложения.*без выбора/i);
    assert.match(prompt,/local_url.*url/);
    assert.match(prompt,/количество не определено.*спецификацию.*НМЦК/);
    assert.match(prompt,/плановый объём.*факт по актам.*лист и ячейку/);
    assert.match(prompt,/деление лимита на тариф не подтверждают заказ/);
    assert.match(prompt,/личны[ех] вложени[яй] поставщика/i);
    assert.doesNotMatch(prompt,/Вложения договоров не открывай|Прочитай только выбранные вложения/);
    assert.equal(prompt.includes(upload.url),files.length>0);
  }
});
test('document instructions and private URLs respect the effective tool settings',()=>{
  const agent={name:'Проверка',prompt:'Проверь условия',skills:[]};
  const args={agent,item:{id:'42'},request:'Сверь сроки',files:[{name:'Акт',url:'private-url'}],server:'zakaz-spb'};
  for(const options of [{documents:false},{shell:false}]){
    agent.options=options;
    const prompt=ctx.assignment(args);
    assert.match(prompt,/detail_cached/);
    assert.doesNotMatch(prompt,/private-url|local_url|Скачай/);
  }
  agent.options={web:false};
  const local=ctx.assignment(args);
  assert.match(local,/local_url/);
  assert.match(local,/private-url/);
  assert.doesNotMatch(local,/estore\.gz-spb\.ru/);
});
