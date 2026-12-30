const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');

function el(tag,attrs,...children){
  return {tag,...attrs,children,append(...items){this.children.push(...items);},
    replaceChildren(...items){this.children=items;},setAttribute(k,v){this[k]=v;}};
}
const ctx=vm.createContext({el,location:{origin:'http://127.0.0.1:12345'},ZakazDocuments:{size:n=>n+' Б'}});
for(const file of ['workflow.js','task-context.js','purchase-fields.js','agents/content.js','tender-drawer.js']){
  vm.runInContext(readFileSync(resolve(__dirname,'../src',file),'utf8'),ctx);
}
const link=(name,href)=>href?el('a',{href},name):null;
const button=(label,onclick)=>el('button',{onclick},label);
function all(node,tag){
  return !node?.children?[]:[...(node.tag===tag?[node]:[]),...node.children.flatMap(child=>all(child,tag))];
}

test('the tasks tab opens linked agent tasks and manual tasks, keeping archived rows accessible',()=>{
  const tasks=[{key:'check',note:3,text:'Проверить партию. Проверка партии нужна до пятницы.',blocking:true,state:'inbox'},
    {note:7,text:'Сверить размеры',state:'later'},{note:4,text:'Старый запрос',state:'done',archived:1}];
  const opened=[];
  const node=ctx.tenderTasks({personal_tasks:tasks},id=>opened.push(id),()=>{});
  const rows=all(node,'button').filter(b=>b.class==='tender-task');
  rows.forEach(b=>b.onclick());
  assert.deepEqual(opened,[3,7,4]);
  assert.equal(all(rows[0],'strong')[0].children[0],'Проверить партию.');
  assert.equal(all(node,'details').length,0);
  assert.equal(all(node,'h4')[0].children[0],'Завершённые и архивные · 1');
});

test('plan orders numeric specification lines, keeps exact totals, and opens a row from the unpriced filter',()=>{
  const items=[{title:'Папка',plan:{line:'10',quantity:'1'},price_kopecks:null},
    {title:'Бумага',plan:{line:'002',quantity:'12',supplier:'Поставщик',unit_kopecks:28553},price_kopecks:342636,url:'https://example.org/p'},
    {title:'Плёнка',plan:{line:'3'},price_kopecks:0}];
  assert.deepEqual(ctx.planRows(items,false).map(i=>i.title),['Бумага','Плёнка','Папка']);
  assert.equal(ctx.planTotal(items.slice(1)).replace(/\s/g,''),'3426,36₽');
  let opened;
  const node=ctx.tenderPlan(items,{inspect:item=>opened=item,link,onFilter(){}});
  assert.equal(all(node,'a')[0].href,'https://example.org/p');
  all(node,'button')[0].onclick();
  const rows=all(node,'button').filter(b=>b.class==='plan-title');
  assert.equal(rows.length,1);
  assert.ok(all(node,'span').some(n=>n.children[0]==='Без цены'));
  rows[0].onclick();
  assert.equal(opened,items[0]);
});

test('source documents use the registry ID, download from this app and retain originals',async()=>{
  const calls=[];
  const call=async(op,data)=>{
    calls.push([op,data.id]);
    return {detail:{files:[{local_id:11,name:'Проект договора.docx',url:'https://example.org/1',size_bytes:22},
      {name:'Расчёт.xlsx',url:'https://example.org/2'}]}};
  };
  const {node,load}=ctx.tenderDocuments({id:'alias',source_key:'estore:867825'},{call,link,button});
  assert.equal(calls.length,0);
  await load();
  assert.deepEqual(calls,[['detail_cached','867825']]);
  assert.deepEqual(all(node,'a').map(a=>a.href),['http://127.0.0.1:12345/registry/files/11','https://example.org/1','https://example.org/2']);
  await all(node,'button')[0].onclick();
  assert.deepEqual(calls[1],['detail_refresh','867825']);
});

test('journal previews show a result even when a date or a task number starts the note',()=>{
  assert.equal(ctx.briefLine('30.12.2026. Сверены цены. Подробности.'),'Сверены цены.');
  assert.equal(ctx.briefLine('30.12.2026, задача №37. В реестре пять предложений.'),'В реестре пять предложений.');
  assert.equal(ctx.briefLine('До 30.12.2026 нужно ответить.'),'До 30.12.2026 нужно ответить.');
  assert.equal(ctx.briefLine('30.12.2026 до 14:00'), '30.12.2026 до 14:00');
  assert.equal(ctx.briefLine('30.12.2026.'),'30.12.2026.');
});

test('registry links stop before punctuation and line breaks, formatted links and literals stay intact',()=>{
  const url='https://example.org/search?withNds=1&view=true';
  assert.equal(ctx.chatMarkdown(url+'.\nРасчёт'), '['+url+']('+url+').\nРасчёт');
  assert.equal(ctx.chatMarkdown('[Оферты]('+url+')'),'[Оферты]('+url+')');
  assert.equal(ctx.chatMarkdown('§ 1 ('+url+'),'),'§ 1 (['+url+']('+url+')),');
  assert.equal(ctx.briefLine('Штраф 8 940 ₽. Дальше длинный текст.'),'Штраф 8 940 ₽.');
});

test('the brief explains a partial estimate, names the correct line and opens the original report without disclosures',()=>{
  const box=el('section',{}),opened=[];
  const r={personal_tasks:[{state:'inbox'}],related_purchases:[{title:'Бумага',plan:{line:'001'}}],
    tender:{detail_url:'https://example.org/tender',offers_url:'https://example.org/offers'},
    estimate:{total:62,priced:7,cost_kopecks:4736749,bid_kopecks:8940000,overhead_included:false},
    risks:'В строке 1 расходятся размеры пачки. '+'Остальные подробности. '.repeat(15),
    next_action:'Не подавать оферту. Пересмотр после ответа заказчика.'};
  const tabs={showTasks:()=>opened.push('tasks'),showPurchases:()=>opened.push('prices')};
  ctx.journalNote=text=>el('p',{},text);
  ctx.renderTenderBrief(box,r,tabs,link,()=>opened.push('report'),()=>opened.push('history'));
  assert.equal(all(box,'details').length,0);
  assert.equal(all(box,'strong')[0].children[0],'Бумага');
  const text=all(box,'p').map(p=>p.children[0]).join(' ');
  assert.match(text,/55 из 62 позиций/);
  assert.match(text,/Прибыль пока посчитать нельзя/);
  assert.match(text,/Пересмотр после ответа заказчика/);
  assert.doesNotMatch(text,/Свернуть|Остальные подробности|Не подавать оферту/);
  assert.deepEqual(all(box,'a').map(a=>a.href),[r.tender.detail_url,r.tender.offers_url]);
  all(box,'button').forEach(b=>b.onclick());
  assert.deepEqual(opened,['tasks','prices','report','history']);
  assert.match(r.risks,/Остальные подробности/);
  assert.match(ctx.partialCost({...r.estimate,priced:61}),/одной позиции/);
  assert.match(ctx.partialCost({...r.estimate,priced:62}),/остальные расходы/);
  assert.equal(ctx.studyPoint('Если не успеем, школа не примет заказ. Доставку придётся оплатить ещё раз.').children[1].children[0],
    'Если не успеем, школа не примет заказ. Доставку придётся оплатить ещё раз.');
});
