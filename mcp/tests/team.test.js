const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const view=vm.createContext({});
vm.runInContext(readFileSync(resolve(__dirname,'../src/team.js'),'utf8'),view);

const lot={profile:'one',id:'42',title:'Поставка бумаги и картриджей',phase:'pricing',links:[{project:'paper',task:8},{project:'zakupki',task:3}]};
const other={...lot,profile:'two',links:[{project:'zakupki',task:4}]};
const done={thread:'first',task:3,phase:'ready',agent:'Поиск закупок'};
const working={thread:'second',task:8,agent:'Проверка закупки',phase:'working',helpers:2};
const batch={thread:'third',task:null,agent:'Поиск закупок',phase:'working',research:{profile:'one',id:'42'}};

test('show active collaborators across board links and the current lot in a batch',()=>{
  const chats=[done,working,batch,{...working,task:4}];
  assert.deepEqual(view.researchCrew(lot,chats),[working,batch]);
  assert.deepEqual(view.researchCrew(other,chats),[chats[3]]);
  assert.deepEqual(view.researchCrew(lot,[done,{...batch,phase:'ready'}]),[done]);
});

test('note suggestions prefer explicit links and exclude personal and unrelated entries',()=>{
  const word={text:'Бумагу можно забрать на складе'};
  const linked={profile:'one',id:'42',text:'Уточнить фасовку'};
  const notes=[{...word,private:true},word,{...word,state:'done'},{...linked,private:true},
    {...word,profile:'two',id:'42'},linked,{text:'Поставка мебели'}];
  assert.deepEqual(view.matchingNotes(lot,notes),[linked,word]);
});

test('digest counts a purchase once and keeps concurrent suppliers, chat questions and note usage',()=>{
  const question={...done,phase:'question'};
  const event={profile:'one',id:'42'};
  const changes=view.visitItems([
    {...event,kind:'question',thread:'first'},{...event,kind:'notes'},
    {...event,kind:'progress'},{...event,kind:'found'},
    {...event,profile:'two',kind:'ready'},{kind:'error',thread:'deleted'}
  ],[lot,{...other,phase:'ready'}],[question]);
  assert.deepEqual(Array.from(changes,x=>x.status),['Нужен ответ','К решению']);
  assert.equal(changes[0].notes,true);
  assert.equal(changes[0].found,true);
  assert.equal(changes[0].chat,question);
});

test('resuming hides stale questions and completed work in the digest',()=>{
  const r={...lot,comment:{task:3,id:5},recorded_at:'2026-12-30T12:00:00Z'};
  const changes=view.visitItems([
    {...lot,kind:'question',thread:'first'},{...lot,kind:'ready'},
    {...lot,kind:'question',thread:'second'}
  ],[r],[{...done,phase:'question',updated_at:'2026-12-30T11:59:00Z'},working]);
  assert.equal(changes.length,0);
});
