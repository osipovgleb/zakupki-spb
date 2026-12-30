const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');

function drawer(){
  const el=(tag,props,...children)=>({
    ...props,children,scrollTop:0,
    setAttribute(key,val){this[key]=val;},
    removeAttribute(key){delete this[key];},
    append(...nodes){this.children.push(...nodes);},
    replaceChildren(){this.children=[];},
    focus(){this.focused=true;}
  });
  const ctx=vm.createContext({el,icon:name=>el('span',{name}),$:id=>id,fit(){}});
  vm.runInContext(readFileSync(resolve(__dirname,'../src/agents/task-tabs.js'),'utf8'),ctx);
  const card=el('div'),chat=el('section',{hidden:true}),reply=el('div');
  const panel=el('aside',{classList:{add(){},remove(){},toggle(){}}});
  const key=el('span'),tools=el('button'),header=el('div',{},key,tools);
  panel.append(header,card);
  key.after=node=>header.children.splice(1,0,node);
  panel.querySelector=selector=>selector==='#p-key'?key:card;
  chat.querySelector=()=>reply;
  const tabs=ctx.taskTabs(panel,chat);
  return {bar:header.children[1],tabs,chat,card,reply,header,key,tools,panel};
}

test('card and chat share the header with the task key and window controls',()=>{
  const {bar,tabs,header,key,tools,panel,card,chat}=drawer();
  tabs.connect(()=>{});
  assert.equal(bar.role,'tablist');
  assert.deepEqual(header.children,[key,bar,tools]);
  assert.deepEqual(panel.children,[header,card,chat,tabs.notes,tabs.purchases,tabs.files,tabs.properties]);
});

test('a plain task keeps its editor and a conversation gets two exclusive tabs',()=>{
  const {bar,tabs,chat,card,reply}=drawer();
  assert.ok(bar.hidden&&chat.hidden&&!card.hidden);
  let calls=0;
  tabs.connect(()=>calls++);
  const [details,dialog]=bar.children;
  assert.equal(bar.children.filter(tab=>!tab.hidden).length,2);
  assert.equal(calls,0);
  assert.equal(details['aria-selected'],'true');
  assert.equal(dialog['aria-controls'],chat.id);
  assert.equal(card['aria-labelledby'],details.id);
  card.scrollTop=200;
  dialog.onclick();
  assert.ok(card.hidden&&!chat.hidden);
  assert.equal(calls,1);
  reply.scrollTop=600;
  card.scrollTop=0;
  details.onclick();
  assert.equal(card.scrollTop,200);
  assert.ok(chat.hidden&&!card.hidden);
  reply.scrollTop=0;
  tabs.open();
  assert.equal(reply.scrollTop,600);
  assert.equal(calls,2);
  tabs.reset();
  assert.ok(bar.hidden&&chat.hidden&&!card.hidden);
  assert.equal(card.scrollTop,0);
  assert.equal(card.role,undefined);
});

test('keyboard navigation moves focus with selection, preserving the active tab on chat refresh',()=>{
  const {bar,tabs,chat}=drawer();
  tabs.connect(()=>{});
  const [details,dialog]=bar.children;
  const key=(target,key)=>bar.onkeydown({target,key,preventDefault(){},stopPropagation(){}});
  key(details,'ArrowRight');
  assert.ok(dialog.focused&&!chat.hidden);
  assert.equal(dialog.tabIndex,0);
  assert.equal(details.tabIndex,-1);
  let called=false;
  tabs.connect(()=>{called=true;});
  assert.ok(called&&!chat.hidden);
  key(dialog,'Home');
  assert.ok(details.focused&&chat.hidden);
});

test('tender tabs work before the chat arrives, skip hidden tabs and clear on change',()=>{
  const {tabs,bar,card,chat}=drawer();
  const [details,dialog,notes,purchases,files,properties]=bar.children;
  tabs.study(true);
  assert.deepEqual(bar.children.filter(t=>!t.hidden).map(t=>t.children[0]),['Карточка','Задачи','Закупки','Документы','Свойства']);
  const key=(target,key)=>bar.onkeydown({target,key,preventDefault(){},stopPropagation(){}});
  key(details,'ArrowRight');
  assert.ok(notes.focused&&!tabs.notes.hidden&&card.hidden);
  tabs.notes.append('draft');
  tabs.connect(()=>{});
  assert.ok(!dialog.hidden&&chat.hidden&&!tabs.notes.hidden);
  key(notes,'ArrowRight');
  assert.ok(purchases.focused&&!tabs.purchases.hidden&&tabs.notes.hidden);
  key(purchases,'ArrowRight');
  assert.ok(files.focused&&!tabs.files.hidden&&tabs.purchases.hidden);
  assert.equal(files['aria-label'],'Документы');
  assert.equal(tabs.files['aria-labelledby'],files.id);
  tabs.files.scrollTop=120;
  key(files,'ArrowRight');
  assert.ok(properties.focused&&!tabs.properties.hidden&&tabs.files.hidden);
  key(properties,'ArrowRight');
  assert.ok(details.focused&&!card.hidden);
  notes.onclick();
  assert.deepEqual(tabs.notes.children,['draft']);
  files.onclick();
  assert.equal(tabs.files.scrollTop,120);
  tabs.study(false);
  assert.ok(!card.hidden&&notes.hidden&&purchases.hidden&&files.hidden&&tabs.files.hidden&&properties.hidden&&tabs.properties.hidden);
  assert.equal(tabs.files.scrollTop,0);
  assert.deepEqual(tabs.notes.children,[]);
  tabs.reset();
  assert.ok(bar.hidden);
});
