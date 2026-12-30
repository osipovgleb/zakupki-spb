const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');

function setup(invoke=async()=>({seconds:120})){
  const calls=[],errors=[];
  let tick;
  const el=(tag,attrs,...children)=>{
    const events={};
    return {...attrs,tag,children,style:{},dataset:{},setSelectionRange(a,b){this.selectionStart=a;this.selectionEnd=b;},setAttribute(k,v){this[k]=v;},
      focus(){},click(){if(!this.disabled)return this.onclick({detail:1});},
      addEventListener(k,fn){events[k]=fn;},dispatchEvent(e){events[e.type]?.(e);},
      setRangeText(text,start,end){this.value=this.value.slice(0,start)+text+this.value.slice(end);}
    };
  };
  const window=new EventTarget();
  let check,visible=true;
  const ctx=vm.createContext({el,window,Event,crypto:require('node:crypto'),setInterval:fn=>{tick=fn;return 1;},clearInterval(){},
    MutationObserver:class {constructor(callback){check=callback;}observe(){}disconnect(){}}
  });
  vm.runInContext(readFileSync(resolve(__dirname,'../src/agents/composer.js'),'utf8'),ctx);
  const input=el('textarea',{value:'',maxLength:8000,selectionStart:0,selectionEnd:0});
  const composer=ctx.chatComposer({input,invoke,submit:op=>calls.push(op),openCodex:()=>calls.push('open'),
    showError:e=>{if(e)errors.push(String(e));},onChange(){},visible:()=>visible});
  const [codex,,,cancel,mic,action]=composer.node.children;
  composer.sync(false,false);
  function type(text){
    input.value=text;
    input.selectionStart=input.selectionEnd=text.length;
    input.dispatchEvent(new Event('input'));
  }
  return {action,cancel,mic,codex,input,type,composer,calls,errors,tick:()=>tick(),hide(){visible=false;check();}};
}

test('the same chat button sends, steers or stops without turning Enter into an interrupt',()=>{
  const {action,composer,type,input,calls,codex}=setup();
  const enter=(extra={})=>input.dispatchEvent({type:'keydown',key:'Enter',preventDefault(){},...extra});
  assert.equal(action.disabled,true);
  type('Проверь смету');
  action.click();
  type('');
  composer.sync(true,false,'Главный','turn-1');
  assert.equal(action.dataset.kind,'stop');
  enter({metaKey:true});
  assert.deepEqual(calls,['send']);
  action.click();
  type('А если дешевле?');
  composer.sync(true,false,'Закупщик',null);
  assert.equal(action.disabled,true);
  composer.sync(true,false,'Закупщик','turn-2');
  assert.equal(action.dataset.kind,'send');
  assert.match(action.title,/Закупщик/);
  enter({shiftKey:true});
  enter({isComposing:true});
  enter();
  type('/compact');
  assert.equal(action.disabled,true);
  composer.sync(false,false);
  enter({metaKey:true});
  codex.click();
  assert.deepEqual(calls,['send','stop','steer','compact','open']);
});
test('dictation replaces only the selection and never sends or stops the current agent',async()=>{
  const {input,composer,type,mic,calls,action}=setup(async op=>op==='voice_start'?{seconds:120}:{text:'новые цены'});
  type('Сравни старые цены и сроки');
  input.selectionStart=7;input.selectionEnd=18;
  composer.sync(true,false,'Закупщик','turn');
  await mic.click();
  assert.equal(composer.locked(),true);
  assert.equal(action.disabled,true);
  await mic.click();
  assert.equal(input.value,'Сравни новые цены и сроки');
  assert.equal(action.disabled,false);
  assert.deepEqual(calls,[]);
});
test('closing a task cancels recording and discards late recognition',async()=>{
  let finish;
  const ops=[];
  const {input,type,mic,hide,composer}=setup(async op=>{
    ops.push(op);
    if(op==='voice_finish')return new Promise(resolve=>{finish=resolve;});
    return {seconds:120};
  });
  type('Черновик');
  await mic.click();
  const pending=mic.click();
  hide();
  finish({text:'Лишний текст'});
  await pending;
  assert.equal(input.value,'Черновик');
  assert.equal(composer.locked(),false);
  assert.deepEqual(ops,['voice_start','voice_finish','voice_cancel']);
});
test('microphone denial preserves the existing draft',async()=>{
  const {input,type,mic,composer,errors}=setup(async()=>{throw Error('Нет доступа');});
  type('Продолжить проверку');
  await mic.click();
  assert.match(errors[0],/Нет доступа/);
  assert.equal(input.value,'Продолжить проверку');
  assert.equal(composer.locked(),false);
});

test('live words replace each previous partial and meter follows the input level',async()=>{
  const frames=[{level:.8,text:'Проверь цены'},{level:0,text:'Проверь цены на бумагу'}];
  const {composer,input,type,mic,tick,cancel,calls}=setup(async op=>op==='voice_poll'?frames.shift():{seconds:120});
  type('Задача на завтра');
  input.selectionStart=0;input.selectionEnd=6;
  await mic.click();
  await tick();
  const bars=composer.node.children[2].children[0].children;
  assert.equal(input.value,'Проверь цены на завтра');
  assert.equal(bars.at(-1).style.height,'21px');
  await tick();
  assert.equal(input.value,'Проверь цены на бумагу на завтра');
  assert.equal(bars.at(-1).style.height,'3px');
  cancel.click();
  assert.equal(input.value,'Задача на завтра');
  assert.equal(input.selectionEnd,6);
  assert.deepEqual(calls,[]);
});
test('a slow poll cannot replace confirmed text or submit a message',async()=>{
  let resolve;
  const {input,type,mic,tick,calls}=setup(async op=>op==='voice_poll'?new Promise(r=>{resolve=r;}):
    op==='voice_start'?{seconds:120}:{text:'товар'});
  type('Проверь');
  await mic.click();
  const pending=tick();
  await mic.click();
  resolve({text:'товары',level:.6});
  await pending;
  assert.equal(input.value,'Проверь товар');
  assert.deepEqual(calls,[]);
});
