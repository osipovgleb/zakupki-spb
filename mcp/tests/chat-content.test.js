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
  assert.match(Object.fromEntries(app.researchFacts({...r,purchase_stage:'skipped'}))['Карточка'],/пропускаем/);
  assert.equal(rows['Смета'],'Не заполнена');
  assert.ok(!('Связи' in rows));
  assert.match(Object.fromEntries(app.researchFacts({...r,estimate:{total:4,priced:2}}))['Смета'],/2 из 4/);
});

test('status history identifies the writer without guessing the author of older records',()=>{
  app.ZakazLocale={fullTime:s=>'МСК '+s};
  const title=s=>({skipped:'Пропускаем',inbox:'Входящие'})[s];
  const c={revision:2,previous_stage:'inbox',stage:'skipped',recorded_at:'07:52'};
  assert.equal(app.purchaseChange(c,title),'Входящие → Пропускаем · Автор неизвестен · МСК 07:52');
  assert.equal(app.purchaseChange({...c,actor:{kind:'ui'}},title),'Входящие → Пропускаем · Пользователь · МСК 07:52');
  assert.match(app.purchaseChange({...c,previous_stage:'skipped',actor:{kind:'agent',name:'Сметчик'}},title),/^Правка · Пропускаем · Агент «Сметчик»/);
  assert.equal(app.historyAuthor({kind:'system'}),'Приложение');
  assert.equal(app.historyAuthor({kind:'mcp',name:'Главный'}),'Клиент MCP');
});
