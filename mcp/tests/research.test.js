const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const view=vm.createContext({});
vm.runInContext(readFileSync(resolve(__dirname,'../src/work.js'),'utf8'),view);

const a={id:'42',in_research:true,phase:'pricing',links:[{project:'pens',task:8},{project:'zakupki',task:3}]};
const b={id:'44',in_research:true,phase:'ready',links:[{project:'zakupki',task:4}]};
const tasks=Object.freeze([
  {id:8,status:'doing'}, {id:4,status:'done'}, {id:9,status:'todo'},
  {id:3,status:'review',tags:['office'],comments:2,priority:1}
].map(t=>Object.freeze(t)));

test('pinned research keeps the original Kanzo cards in board order, one per purchase',()=>{
  const index=view.researchIndex([a,b]);
  const rows=view.researchTasks(tasks,index);
  assert.deepEqual(rows.map(t=>t.id),[4,3]);
  assert.equal(rows[1],tasks[3]);
  assert.equal(index.byTask.get(8),a);
  assert.equal(index.byTask.get(3),a);
  assert.equal(index.byTask.get(9),undefined);
  assert.equal(tasks.length,4);
  assert.deepEqual(view.researchTasks(tasks,view.researchIndex([])),[]);
});

test('refresh picks up a new task link and research phase without changing Kanzo status',()=>{
  const updated={...a,phase:'checking',links:[{project:'zakupki',task:9}]};
  const index=view.researchIndex([updated,{...b,links:[]}]);
  assert.deepEqual(view.researchTasks(tasks,index,'checking'),[tasks[2]]);
  assert.equal(tasks[2].status,'todo');
  assert.equal(index.byTask.has(3),false);
});

test('archiving hides the research card and restoring returns the same task',()=>{
  const archived={...a,archived:true,in_research:false};
  const index=view.researchIndex([archived,b]);
  assert.deepEqual(view.researchTasks(tasks,index),[tasks[1]]);
  assert.equal(index.byTask.get(3),archived);
  const restored=view.researchIndex([{...archived,archived:false,in_research:true},b]);
  assert.deepEqual(view.researchTasks(tasks,restored),[tasks[1],tasks[3]]);
});

test('decisions remove the original task from research but leave its journal accessible',()=>{
  for(const stage of ['planned','bid','submitted','won','executing','completed','skipped','lost']){
    const record={...a,purchase_stage:stage,in_research:false};
    const index=view.researchIndex([record,b]);
    assert.deepEqual(view.researchTasks(tasks,index),[tasks[1]]);
    assert.equal(index.byTask.get(3),record);
  }
});

test('dropping a feed row saves it first, adding it to a custom board does not launch research',async()=>{
  const calls=[];
  const call=async (op,input)=>{calls.push([op,JSON.parse(JSON.stringify(input))]);return {task:7};};
  const key={id:'42'};
  const feed={...key,from_feed:true,title:'Public'};
  await view.placePurchase(call,feed,{project:'pens'});
  assert.deepEqual(calls.splice(0),[['feed_save',key],['project_link',{...key,project:'pens'}]]);
  await view.placePurchase(call,key,{project:'pens'});
  assert.deepEqual(calls.splice(0),[['project_link',{...key,project:'pens'}]]);
  await view.placePurchase(call,feed,{research:true});
  assert.deepEqual(calls,[['research_enqueue',{...key,from_feed:true}]]);
});

test('dropping a Kanzo card resolves its purchase, ignores unrelated tasks and never moves a task',async()=>{
  const calls=[];
  const call=async (op,input)=>{
    calls.push(op);
    if(op==='task_context')return input.task===7?{card:{id:'42'}}:{card:null};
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
      emit(type,target,point={}){
        const event={target,...point,dataTransfer:{types:[],setData(type,text){this[type]=text;}},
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
  const orders=element(),personal=element();
  const active=view.installPurchaseDrop(nav,research,state,(source,board)=>saved.push([source.id,board]),{orders,notes:personal});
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
  state.dragging=3;
  nav.children=[orders,personal,pens];
  nav.children.forEach((child,i)=>{
    child.getBoundingClientRect=()=>({left:0,right:240,top:i*40,bottom:i*40+38});
    child.closest=()=>child;
  });
  for(const clientY of [18,58,96]){
    doc.emit('dragstart',card);
    const point={clientX:50,clientY};
    assert.equal(nav.emit('dragenter',nav,point).dataTransfer.dropEffect,'move');
    assert.ok(nav.emit('drop',nav,point).defaultPrevented);
    doc.emit('dragend',card);
  }
  state.on='shared';
  doc.emit('dragstart',card);
  nav.emit('drop',link);
  assert.deepEqual(JSON.parse(JSON.stringify(saved)),[
    ['42',{project:'pens',name:'Ручки'}],['42',{research:true,name:'Исследования'}],
    ['42',{orders:true,name:'Закупки'}],['42',{notes:true,name:'Мои задачи'}],['42',{project:'pens',name:'Ручки'}]
  ]);
});

test('feed identifies the shared task and journal by public procedure',()=>{
  const placements=[{source_key:'estore:42',task:3,projects:['zakupki','pens']}];
  const record={...a,source_key:'estore:42',id:'stored-id'};
  const collision={...b,source_key:'["https://example.org/42","42"]'};
  const entry=view.feedCardIndex(placements,[collision,record]).get('estore:42');
  assert.equal(entry.record,record);
  assert.equal(entry.task,3);
  assert.equal(view.feedCardIndex([], [collision]).has('estore:42'),false);
});

test('a transfer removes the row from research but keeps the drawer, journal and task',async()=>{
  const moved={...a,destination:'pens',in_research:false};
  const index=view.researchIndex([moved,b]);
  assert.equal(index.byTask.get(3),moved);
  assert.deepEqual(view.researchTasks(tasks,index),[tasks[1]]);
  const calls=[];
  await view.placePurchase(async(op,input)=>calls.push([op,JSON.parse(JSON.stringify(input))]),
    {id:'42',moveFromResearch:true},{project:'pens'});
  assert.deepEqual(calls,[['project_link',{id:'42',project:'pens',move_from_research:true}]]);
});
