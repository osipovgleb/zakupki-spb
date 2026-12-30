const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const view=vm.createContext({});
vm.runInContext(readFileSync(resolve(__dirname,'../src/work.js'),'utf8'),view);

const a={profile:'one',id:'42',phase:'pricing',links:[{project:'pens',task:8},{project:'zakupki',task:3}]};
const b={profile:'two',id:'42',phase:'ready',links:[{project:'zakupki',task:4}]};
const tasks=Object.freeze([
  {id:8,status:'doing'}, {id:4,status:'done'}, {id:9,status:'todo'},
  {id:3,status:'review',tags:['office'],comments:2,priority:1}
].map(t=>Object.freeze(t)));

test('pinned research keeps the original Kanzo cards in board order, one per profile and purchase',()=>{
  const index=view.researchIndex([a,b]);
  const rows=view.researchTasks(tasks,index);
  assert.deepEqual(rows.map(t=>t.id),[4,3]);
  assert.equal(rows[1],tasks[3]);
  assert.equal(index.byTask.get(8),a);
  assert.equal(index.byTask.get(3),a);
  assert.equal(index.byTask.get(9),undefined);
  assert.equal(tasks.length,4);
});

test('native filters, supplier and phase intersect without promoting a secondary task',()=>{
  const index=view.researchIndex([a,b]);
  assert.deepEqual(view.researchTasks(tasks,index,'one','pricing'),[tasks[3]]);
  assert.deepEqual(view.researchTasks(tasks,index,'two','pricing'),[]);
  assert.deepEqual(view.researchTasks(tasks.slice(0,2),index,'one'),[]);
  assert.deepEqual(view.researchTasks(tasks,index,'','ready'),[tasks[1]]);
  assert.deepEqual(view.researchTasks(tasks,view.researchIndex([])),[]);
});

test('refresh picks up a new task link and research phase without changing Kanzo status',()=>{
  const updated={...a,phase:'checking',links:[{project:'zakupki',task:9}]};
  const index=view.researchIndex([updated,{...b,links:[]}]);
  assert.deepEqual(view.researchTasks(tasks,index,'','checking'),[tasks[2]]);
  assert.equal(tasks[2].status,'todo');
  assert.equal(index.byTask.has(3),false);
});

test('one procurement stays on one card when researched for two suppliers',()=>{
  const first={...a,source_key:'estore:42',links:[{project:'zakupki',task:3,profile:'one',id:'42'}]};
  const second={...b,source_key:first.source_key,links:first.links};
  const index=view.researchIndex([second,first]);
  assert.deepEqual(view.researchTasks(tasks,index),[tasks[3]]);
  assert.deepEqual(view.researchTasks(tasks,index,'two','ready'),[tasks[3]]);
  assert.equal(view.researchVariant(index,3,'',''),first);
  assert.equal(view.researchVariant(index,3,'two','ready'),second);
});

test('dropping a feed row saves it first, adding it to a custom board does not launch research',async()=>{
  const calls=[];
  const call=async (op,input)=>{calls.push([op,JSON.parse(JSON.stringify(input))]);return {task:7};};
  const key={profile:'one',id:'42'};
  const feed={...key,from_feed:true,title:'Public'};
  await view.placePurchase(call,feed,{project:'pens'});
  assert.deepEqual(calls.splice(0),[['feed_save',{...key,from_feed:true}],['project_link',{...key,project:'pens'}]]);
  await view.placePurchase(call,key,{project:'pens'});
  assert.deepEqual(calls.splice(0),[['project_link',{...key,project:'pens'}]]);
  await view.placePurchase(call,feed,{research:true});
  assert.deepEqual(calls,[['research_enqueue',{...key,from_feed:true}]]);
});

test('dropping a Kanzo card resolves its purchase, ignores unrelated tasks and never moves a task',async()=>{
  const calls=[];
  const call=async (op,input)=>{
    calls.push(op);
    if(op==='task_context')return input.task===7?{card:{profile:'one',id:'42'}}:{card:null};
    assert.equal(input.project,'pens');
    assert.equal(input.id,'42');
    return {task:7,included:true};
  };
  await view.placePurchase(call,{task:7},{project:'pens'});
  await assert.rejects(view.placePurchase(call,{task:8},{project:'pens'}),/нет связанной закупки/);
  assert.deepEqual(calls,['task_context','project_link','task_context']);
});

test('sidebar accepts only a local purchase, highlights one destination and handles a drop once',()=>{
  function element(){
    const classes=new Set(),listeners={};
    return {classes,classList:{add:c=>classes.add(c),remove:c=>classes.delete(c)},
      addEventListener:(type,fn)=>listeners[type]=fn,contains(other){return other===this;},
      emit(type,target){
        const event={target,dataTransfer:{types:[],setData(type,text){this[type]=text;}},
          preventDefault(){this.defaultPrevented=true;}};
        listeners[type](event);
        return event;
      }};
  }
  const doc=element(),nav=element(),research=element(),pens=element();
  nav.ownerDocument=doc;
  pens.dataset={slug:'pens'};
  pens.querySelector=()=>({textContent:'Ручки'});
  const link={closest:()=>pens},notes={closest:()=>null};
  const state={on:'local',board:{projects:[pens.dataset]}};
  const saved=[];
  const active=view.installPurchaseDrop(nav,research,state,(source,board)=>saved.push([source.id,board]));
  const card=view.draggablePurchase({},{from_feed:true,id:'42'});
  assert.equal(card.draggable,true);
  doc.emit('dragstart',{});
  assert.ok(!nav.emit('drop',link).defaultPrevented);
  const start=doc.emit('dragstart',card);
  assert.equal(start.dataTransfer['text/plain'],'Закупка');
  assert.ok(active()&&nav.classes.has('accepts-purchase'));
  assert.equal(nav.emit('dragover',link).dataTransfer.dropEffect,'copy');
  assert.ok(pens.classes.has('purchase-target'));
  assert.ok(!nav.emit('dragover',notes).defaultPrevented);
  assert.ok(!pens.classes.size);
  nav.emit('dragover',research);
  assert.ok(research.classes.has('purchase-target'));
  nav.emit('dragover',link);
  assert.ok(!research.classes.size);
  assert.ok(nav.emit('drop',link).defaultPrevented);
  assert.ok(!active()&&!nav.classes.size&&!pens.classes.size);
  nav.emit('drop',link);
  doc.emit('dragend',card);
  doc.emit('dragstart',card);
  nav.emit('drop',research);
  doc.emit('dragstart',card);
  doc.emit('dragend',card);
  nav.emit('drop',link);
  state.on='shared';
  doc.emit('dragstart',card);
  nav.emit('drop',link);
  assert.deepEqual(JSON.parse(JSON.stringify(saved)),[
    ['42',{project:'pens',name:'Ручки'}],['42',{research:true,name:'Исследования'}]
  ]);
});
