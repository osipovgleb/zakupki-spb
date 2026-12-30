const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const view=vm.createContext({});
vm.runInContext(readFileSync(resolve(__dirname,'../src/team.js'),'utf8'),view);

const lot={id:'42',title:'Поставка бумаги и картриджей',phase:'pricing',links:[{project:'paper',task:8},{project:'zakupki',task:3}]};
const other={...lot,id:'43',links:[{project:'zakupki',task:4}]};
const done={thread:'first',task:3,phase:'ready',agent:'Поиск закупок'};
const working={thread:'second',task:8,agent:'Проверка закупки',phase:'working',helpers:2};
const batch={thread:'third',task:null,agent:'Поиск закупок',phase:'working',research:{id:'42'}};

test('show active collaborators across board links and the current lot in a batch',()=>{
  const chats=[done,working,batch,{...working,task:4}];
  assert.deepEqual(view.researchCrew(lot,chats),[working,batch]);
  assert.deepEqual(view.researchCrew(other,chats),[chats[3]]);
  assert.deepEqual(view.researchCrew(lot,[done,{...batch,phase:'ready'}]),[done]);
});

test('note suggestions prefer explicit links and matching open notes',()=>{
  const word={text:'Бумагу можно забрать на складе'};
  const linked={id:'42',text:'Уточнить фасовку'};
  const notes=[word,{...word,state:'done'},
    {...word,id:'43'},linked,{text:'Поставка мебели'}];
  assert.deepEqual(view.matchingNotes(lot,notes),[linked,word]);
});

test('tender notes require a direct link or a shared source even when another title matches',()=>{
  const same={purchases:[{id:'old',source_key:'estore:42'}]};
  const direct={purchases:[{id:'43'},{id:'42'}],state:'done'};
  const others=[{text:lot.title},{id:'43'},{id:'42',task_key:'call'}];
  assert.deepEqual(view.linkedNotes({...lot,source_key:'estore:42'},[same,...others,direct]),[same,direct]);
});
