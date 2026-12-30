const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');
const app=vm.createContext({});
for(const name of ['content','outcome']){
  vm.runInContext(readFileSync(resolve(__dirname,'../src/agents/'+name+'.js'),'utf8'),app);
}

test('Codex file and web destinations with spaces work without changing literal code',()=>{
  const link='[Смета](<file:///Users/user/Agents/Мои файлы (1).html>)';
  const source=link+'\n[Сайт](<https://example.org/one two>)';
  assert.equal(app.chatMarkdown(source),'[Смета](file:///Users/user/Agents/Мои%20файлы%20%281%29.html)\n[Сайт](https://example.org/one%20two)');
  for(const text of ['`'+link+'`','```md\n'+link+'\n```','```\n'+link,'[x](<javascript:alert(1)>)']){
    assert.equal(app.chatMarkdown(text),text);
  }
});

test('journal summary distinguishes unfinished costs from the recorded decision',()=>{
  const r={phase:'pricing',note:'**Не участвовать.** Срок истёк.',purchase_revision:1,has_decision:false,related_count:0};
  assert.equal(app.researchExcerpt(r),'Не участвовать.');
  assert.equal(app.researchExcerpt({...r,comment:{task:2}}),'');
  assert.equal(app.researchExcerpt({...r,phase:'queued'}),'');
  const rows=Object.fromEntries(app.researchFacts(r));
  assert.match(rows['Карточка'],/решение не записано/);
  assert.equal(rows['Смета'],'Не заполнена');
  assert.ok(!('Связи' in rows));
  assert.match(Object.fromEntries(app.researchFacts({...r,estimate:{total:4,priced:2}}))['Смета'],/2 из 4/);
});
