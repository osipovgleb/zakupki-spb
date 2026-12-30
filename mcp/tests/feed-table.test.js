const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const view=vm.createContext({});
vm.runInContext(readFileSync(resolve(__dirname,'../src/feed-table.js'),'utf8'),view);

test('local preferences preserve order, sanitize invalid keys and keep a data column',()=>{
  const custom='field:Поставка\nАдрес';
  const saved=view.feedLayout({keys:['customer','missing',custom,'customer','phase'],sort:custom,desc:true});
  assert.deepEqual([...saved.keys],['customer',custom,'phase']);
  assert.equal(saved.sort,custom);
  assert.equal(saved.desc,true);
  for(const keys of [null,'title',[],['phase'],['toString',null]]){
    const defaults=view.feedLayout({keys,sort:'bad'});
    assert.ok(defaults.keys.includes('title'));
    assert.equal(defaults.sort,'published');
    assert.equal(defaults.desc,true);
  }
  assert.equal(view.feedLayout({keys:['number'],sort:'title'}).sort,'number');
  assert.deepEqual([...view.feedLayout({keys:['title','profit','roi'],sort:'roi'}).keys],['title']);
});

test('column dragging inserts on the selected side and preserves unchanged layouts',()=>{
  const keys=['title','customer','max_sum','phase'];
  assert.deepEqual(view.moveFeedColumn(keys,'title','max_sum',true),['customer','max_sum','title','phase']);
  assert.deepEqual(view.moveFeedColumn(keys,'phase','customer',false),['title','phase','customer','max_sum']);
  assert.equal(view.moveFeedColumn(keys,'customer','max_sum',false),keys);
  assert.equal(view.moveFeedColumn(keys,'max_sum','customer',true),keys);
  assert.equal(view.moveFeedColumn(keys,'title','title',true),keys);
  assert.equal(view.moveFeedColumn(keys,'missing','customer',false),keys);
  assert.deepEqual(keys,['title','customer','max_sum','phase']);
});

test('sorts the full feed numerically before slicing, with unknowns last in both directions',()=>{
  const rows=Array.from({length:65},(_,i)=>({max_sum:String(100+i)}));
  rows.push({max_sum:'9.10'},{max_sum:'0'},{max_sum:null},{});
  view.feedSort(rows,'max_sum',false,r=>r.max_sum);
  assert.deepEqual(rows.slice(0,3).map(r=>r.max_sum),['0','9.10','100']);
  view.feedSort(rows,'max_sum',true,r=>r.max_sum);
  assert.equal(rows[0].max_sum,'164');
  assert.deepEqual(rows.slice(-3).map(r=>r.max_sum),['0',null,undefined]);
});

test('handles Russian titles, contract dates, percentages and Moscow refresh times',()=>{
  function order(key,...values){return view.feedSort(values,key,false,v=>v);}
  assert.deepEqual(order('customer','Школа 10','школа 2','Банк'),['Банк','школа 2','Школа 10']);
  assert.deepEqual(order('contract_deadline','01.01.2027','31.12.2026'),['31.12.2026','01.01.2027']);
  assert.deepEqual(order('field:Общее\nРазмер аванса (%)','10','2,50',''),['2,50','10','']);
  assert.equal(view.feedStamp(Date.parse('2026-12-30T02:12Z')/1000),'30.12 · 05:12');
  assert.equal(view.feedStamp(Date.parse('2026-12-31T21:04Z')/1000),'01.01 · 00:04');
  assert.equal(view.feedStamp(null),'');
});

test('header buttons toggle direction across the whole feed and restore it on reopening',()=>{
  function el(tag,attrs,...children){
    return {tag,attrs,children,dataset:{},style:{},append(...items){children.push(...items);},
      prepend(...items){children.unshift(...items);},
      setAttribute(k,v){attrs[k]=v;}};
  }
  const storage=new Map();
  const ctx=vm.createContext({el,localStorage:{getItem:k=>storage.get(k),setItem:(k,v)=>storage.set(k,v)}});
  for(const file of ['work.js','feed-table.js']){
    vm.runInContext(readFileSync(resolve(__dirname,'../src/'+file),'utf8'),ctx);
  }
  const rows=[{id:'1',title:'Б',max_sum:'2',published:'2026-12-30T09:00'},
    {id:'2',title:'А',max_sum:'10',published:'2026-12-29T09:00'}];
  const render=()=>{
    let table,view;
    const redraw=()=>view.render([...rows],1,0);
    view=ctx.installFeedTable({container:{append:t=>table=t},redraw,
      button:(label,click)=>el('button',{click},label),phases:{},drawer:{id:()=>null},
      recordFor:()=>null,local:String,at:Date.parse,money:String});
    redraw();
    return {top:()=>table.children[2].children[0].children[0].children[0].dataset.id,
      price:()=>table.children[1].children[0].children[2]};
  };
  const feed=render();
  assert.equal(feed.top(),'1');
  feed.price().children[0].children[0].attrs.click();
  assert.equal(feed.price().attrs['aria-sort'],'descending');
  assert.equal(feed.top(),'2');
  const reopened=render();
  assert.equal(reopened.top(),'2');
  reopened.price().children[0].children[0].attrs.click();
  assert.equal(reopened.price().attrs['aria-sort'],'ascending');
  assert.equal(reopened.top(),'1');
});

test('a tender row opens the registry and only its research cell opens the board',()=>{
  const calls=[];
  function el(tag,attrs,...children){
    return {tag,attrs,children,dataset:{},style:{},append(...items){children.push(...items);},
      prepend(...items){children.unshift(...items);},
      setAttribute(k,v){attrs[k]=v;}};
  }
  const ctx=vm.createContext({el,icon:()=>null,window:{getSelection:()=>null},ZakazLocale:{fullTime:()=> '07:52 МСК'}});
  for(const file of ['work.js','agents/outcome.js','feed-table.js']){
    vm.runInContext(readFileSync(resolve(__dirname,'../src/'+file),'utf8'),ctx);
  }
  let table,enqueueing=false;
  const feed=ctx.installFeedTable({
    container:{append:t=>table=t},button:(text,click)=>el('button',{click},text),
    drawer:{id:()=>null,show:row=>calls.push('preview '+row.id)},
    recordFor:r=>r.id==='1'?{phase:'checking'}:r.record,phases:{checking:'Проверка'},
    stageTitle:s=>({inbox:'Входящие',skipped:'Пропускаем'})[s],
    act:row=>calls.push('phase '+row.id),isEnqueueing:row=>enqueueing&&row.id==='2'
  });
  feed.render([{id:'1',title:'Сохранена'},{id:'2',title:'Новая'}],2,0);
  const [saved,fresh]=table.children[2].children;
  for(const [row,caption] of [[saved,'Проверка'],[fresh,'Исследовать']]){
    const [title]=row.children[0].children;
    const [phase]=row.children.at(-1).children;
    assert.equal(row.children[0].children.length,1);
    assert.equal(title.attrs['aria-controls'],'registry-drawer');
    assert.equal(phase.children[0],caption);
    title.attrs.click();
    row.onclick({target:{closest:()=>title}});
    row.onclick({target:{closest:()=>null}});
    phase.attrs.click();
    row.onclick({target:{closest:()=>phase}});
  }
  assert.deepEqual(calls,['preview 1','preview 1','phase 1','preview 2','preview 2','phase 2']);
  enqueueing=true;
  feed.render([{id:'2',title:'Новая'}],1,0);
  const pending=table.children[2].children[0].children.at(-1).children[0];
  assert.equal(pending.children[0],'Добавляем…');
  assert.equal(pending.disabled,true);
  const record={in_research:false,purchase_stage:'skipped',stage_change:{
    previous_stage:'inbox',stage:'skipped',revision:2,actor:null}};
  feed.render([{id:'3',title:'Пропущена',record}],1,0);
  const status=table.children[2].children[0].children.at(-1);
  assert.equal(status.children[0].children[0],'Пропускаем');
  assert.match(status.children[0].title,/Входящие → Пропускаем · Автор неизвестен · 07:52 МСК/);
  assert.equal(status.children.at(-1).children[0],'Автор неизвестен');
});
