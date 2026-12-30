const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm');
const view=vm.createContext({});
vm.runInContext(require('node:fs').readFileSync(require('node:path').resolve(__dirname,'../src/workflow.js'),'utf8'),view);

test('a board reflects the decision and open questions, not the last pricing tool',()=>{
  assert.equal(view.studyColumn({phase:'pricing'}),'todo');
  assert.equal(view.studyColumn({phase:'pricing',waiting:true}),'doing');
  assert.equal(view.studyColumn({phase:'ready'}),'review');
  assert.equal(view.studyColumn({phase:'ready',workflow:'approved'}),'approved');
  assert.equal(view.studyColumn({destination:'pens'}),'transferred');
  assert.equal(view.studyColumn({destination:'pens',workflow:'completed'}),'done');
  assert.equal(view.studyColumn({phase:'ready',archived:true}),'archive');
});
test('a negative recommendation goes to review without an approval, archive or owner task',()=>{
  const r={phase:'not_recommended',revision:3,forecast:null,events:[{kind:'chat_ready',revision:3}]};
  assert.equal(view.studyColumn(r),'review');
  assert.match(view.studyLabel(r),/не участвовать/i);
  assert.match(view.currentStep(r),/не участвовать/i);
  assert.equal(view.studyColumn({...r,waiting:true}),'doing');
  assert.equal(view.studyColumn({...r,archived:true}),'archive');
  assert.equal(view.studyColumn({...r,column:'todo'}),'todo');
});
test('the owner can disagree with a recommendation once all costs are known',()=>{
  const flow=view.installLifecycle({button:name=>name,actions:(...buttons)=>buttons,select:()=>({})});
  const r={phase:'not_recommended',related_purchases:[{plan:{status:'planned'}}]};
  const canApprove=record=>flow.controls(record).includes('Одобрить участие');
  assert.equal(canApprove(r),false);
  r.forecast={profit_kopecks:-2500};
  assert.equal(canApprove(r),true);
  assert.equal(canApprove({...r,waiting:true}),false);
  assert.equal(canApprove({...r,related_purchases:[]}),false);
});
test('ROI is red at a loss, green at 100%, and unknown without a forecast',()=>{
  assert.equal(view.roiHue(-12),0);assert.equal(view.roiHue(0),0);
  assert.equal(view.roiHue(100),130);assert.equal(view.roiHue(180),130);
  assert.equal(view.roiHue(undefined),null);
});
test('only complete commands in a tender chat approve',()=>{
  assert.equal(view.decisionCommand('Участвуем!'),'approved');
  for(const text of ['не участвуем','Участвуем?','Если выгодно, участвуем','> Участвуем'])assert.equal(view.decisionCommand(text),null);
});

test('the existing search accepts the public number or words from a tender title',()=>{
  const r={id:'internal',source_key:'estore:867993',title:'Учебные пособия для детского сада',customer:'Василёк'};
  for(const q of ['№ 867993','№867993','internal','детского пособия','Василек'])assert.ok(view.tenderMatch(r,q),q);
  for(const q of ['','Другая школа','867992'])assert.ok(!view.tenderMatch(r,q),q);
});

test('a saved column overrides automatic placement until archive or a new journal entry',()=>{
  assert.equal(view.studyColumn({column:'doing',phase:'ready'}),'doing');
  assert.equal(view.studyColumn({column:'review',archived:true}),'archive');
  assert.equal(view.studyColumn({column:null,phase:'ready'}),'review');
  assert.equal(view.archiveLabel({archived:true,workflow:'research'}),'В архиве');
  assert.equal(view.archiveLabel({archived:true,workflow:'rejected'}),'Архив · Отклонено');
});

test('ROI before overhead is labelled, missing prices never produce a percent',()=>{
  const e={total:2,priced:2,bid_kopecks:1100,cost_kopecks:1000,overhead_included:false};
  assert.equal(view.studyReturn({estimate:e,archived:true}).roi,10);
  assert.equal(view.studyReturn({estimate:e}).preliminary,true);
  assert.equal(view.studyReturn({estimate:{...e,priced:1}}),null);
  assert.equal(view.studyReturn({estimate:{...e,cost_kopecks:0}}),null);
  assert.equal(view.studyReturn({estimate:e,forecast:{roi:0}}).roi,0);
});
test('steps reflect the latest revision, including a pause and a failed restart',()=>{
  const r={revision:2,history:[{revision:2},{revision:1}],events:[
    {seq:3,revision:2,kind:'answer_start'},{seq:2,revision:1,kind:'answer'},{seq:1,revision:1,kind:'question'}]};
  assert.deepEqual(Array.from(view.studyTimeline(r),e=>e.seq||'journal'),[3,'journal',2,1,'journal']);
  assert.equal(view.currentStep(r),'Агент работает');
  assert.match(view.currentStep({...r,waiting:true}),/ответ/);
  assert.match(view.currentStep({...r,followup_error:'Нет агента'}),/Не удалось/);
  assert.equal(view.currentStep({...r,archived:true}),'В архиве');
  assert.match(view.currentStep({...r,revision:3,phase:'ready',events:[{kind:'chat_ready',revision:2}]}),/за вами/);
});

test('every column uses Kanzo folding, saved independently for each board',()=>{
  const storage=new Map(),columns=[];
  let board='research';
  const env=vm.createContext({
    localStorageGet:key=>storage.get(key),localStorageSet:(key,value)=>storage.set(key,value),
    isCollapsed:s=>s==='done',document:{querySelector:()=>null,querySelectorAll:q=>q.startsWith('#columns')?columns:[]},
    el:(_,attrs)=>({...attrs,setAttribute(key,val){this[key]=val;}}),
    showCollapsed(){for(const col of columns)col.folded=env.isCollapsed(col.dataset.status);}
  });
  vm.runInContext(require('node:fs').readFileSync(require('node:path').resolve(__dirname,'../src/workflow.js'),'utf8'),env);
  for(const status of ['todo','doing','review','approved','transferred','done','archive']){
    const col={dataset:{status},childNodes:[{nodeType:3,textContent:status}],append(b){assert.ok(!this.toggle);this.toggle=b;},
      addEventListener(_,fn){this.expand=fn;},querySelector(q){return q==='h2'?this:this.toggle;},scrollIntoView(){},
      classList:{contains:()=>col.folded}};
    columns.push(col);
  }
  env.installColumnFolding(()=>board);
  env.boardTitles({archive:'Архив'});
  assert.equal(columns.filter(c=>c.folded).length,1);
  const archive=columns.at(-1);
  archive.toggle.onclick({stopPropagation(){}});
  assert.equal(archive.toggle['aria-expanded'],'false');
  assert.equal(archive.toggle.title,'Развернуть · Архив');
  for(board of ['notes','project.local.zakupki','project.local.office']){
    env.showCollapsed();
    assert.equal(archive.folded,false);
    assert.equal(columns[5].folded,board!=='notes');
  }
  board='research';env.showCollapsed();
  assert.equal(archive.folded,true);
  archive.expand();
  assert.equal(archive.folded,false);
  assert.equal(archive.toggle['aria-expanded'],'true');
});
