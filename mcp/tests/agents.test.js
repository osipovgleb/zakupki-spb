const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const ctx=vm.createContext({});
for(const file of ['work.js','agents/assignment.js']){
  vm.runInContext(readFileSync(resolve(__dirname,'../src',file),'utf8'),ctx);
}
test('agent assignment uses the agent goal and shared knowledge',()=>{
  const agent={name:'Логист',prompt:'Сверь даты'};
  const args={agent,task:3,request:'Посчитай',server:'zakaz-spb'};
  const auto=ctx.assignment(args);
  assert.match(auto,/kanzo_boards.*excluded.*project_link.*kanzo_boards/);
  for(const part of ['Сверь даты','Сам решай','№3','доступен терминал','веб-поиск','knowledge_get','board_field_values'])assert.ok(auto.includes(part));
  assert.match(ctx.assignment({...args,solo:true}),/Не запускай субагентов/);
});
test('agents can discover and read public and local documents without a file selection',()=>{
  const agent={name:'Проверка',prompt:'Проверь условия'};
  const prompt=ctx.assignment({agent,task:4,plan:'Продолжай исследование',request:'Проверь сроки',server:'zakaz-spb'});
  assert.match(prompt,/detail_cached.*detail\.files/);
  assert.match(prompt,/проект договора.*приложения.*без выбора/i);
  assert.match(prompt,/local_url.*url.*estore\.gz-spb\.ru/);
  assert.match(prompt,/количество не определено.*спецификацию.*НМЦК/);
  assert.match(prompt,/плановый объём.*факт по актам.*лист и ячейку/);
  assert.match(prompt,/деление лимита на тариф не подтверждают заказ/);
  assert.match(prompt,/task_context и documents.*next_offset.*workspace_search.*\/contracts\/file\//);
  assert.match(prompt,/Не передавай локальные файлы и их содержимое во внешние сервисы/);
});

test('directory and assignments only offer agents the user has saved',async()=>{
  const items=[];
  const view=vm.createContext({el:()=>({prepend(){}}),icon:()=>null});
  for(const file of ['agents/models.js','agents.js'])vm.runInContext(readFileSync(resolve(__dirname,'../src',file),'utf8'),view);
  const brief=view.installAgents({call:async method=>{
    assert.equal(method,'agents');
    return {items};
  }});
  assert.deepEqual(await brief.available(),[]);
  items.push({name:'Мой агент',revision:1},{name:'Проверка договора',revision:2});
  assert.deepEqual(await brief.available(),items);
});
