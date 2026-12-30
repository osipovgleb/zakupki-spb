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
  assert.equal(view.feedStamp(Date.parse('2026-12-30T02:12Z')/1000),'30.12 5:12');
  assert.equal(view.feedStamp(Date.parse('2026-12-31T21:04Z')/1000),'01.01 0:04');
  assert.equal(view.feedStamp(null),'');
});

test('header buttons toggle direction across the whole feed and restore it on reopening',()=>{
  function el(tag,attrs,...children){
    return {tag,attrs,children,dataset:{},style:{},append(...items){children.push(...items);},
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
  feed.price().children[0].attrs.click();
  assert.equal(feed.price().attrs['aria-sort'],'descending');
  assert.equal(feed.top(),'2');
  const reopened=render();
  assert.equal(reopened.top(),'2');
  reopened.price().children[0].attrs.click();
  assert.equal(reopened.price().attrs['aria-sort'],'ascending');
  assert.equal(reopened.top(),'1');
});
