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
