const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const ctx=vm.createContext({});
vm.runInContext(readFileSync(resolve(__dirname,'../src/agents.js'),'utf8'),ctx);
test('public contract and annexes are independent of the supplier file selection',()=>{
  const agent={name:'Проверка',prompt:'Проверь условия',skills:[]};
  const args={agent,task:4,plan:'Продолжай исследование',request:'Проверь сроки',server:'zakaz-spb'};
  const upload={name:'Проект договора.docx',url:'http://127.0.0.1:18787/contracts/file/3?profile=p&id=42'};
  for(const files of [[],[upload]]){
    const prompt=ctx.assignment({...args,files});
    assert.match(prompt,/detail_cached.*detail\.files/);
    assert.match(prompt,/проект договора.*приложения.*без выбора/i);
    assert.match(prompt,/local_url.*url/);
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
