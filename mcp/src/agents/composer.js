// The recording belongs to this composer, never to the currently selected task.
const composerIcons={
  codex:'<path d="M14 4h6v6m0-6L10 14M11 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-5"/>',
  mic:'<rect x="9" y="2.5" width="6" height="12" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3.5"/>',
  send:'<path d="M12 19V5m-6 6 6-6 6 6" stroke-width="2.3"/>',
  stop:'<rect x="6" y="6" width="12" height="12" rx="2.3" fill="currentColor" stroke="none"/>',
  done:'<path d="m5 12 4.5 4.5L19 7" stroke-width="2.2"/>',
  cancel:'<path d="m6 6 12 12M18 6 6 18"/>'
};
function composerIcon(button,kind,label){
  if(button.dataset.kind===kind&&button.title===label)return;
  button.dataset.kind=kind;
  button.title=label;
  button.setAttribute('aria-label',label);
  button.innerHTML='<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">'+composerIcons[kind]+'</svg>';
}
function dictatedText(before,after,text){
  const left=before&&!/\s$/.test(before)?' ':'';
  const right=after&&!/^[\s,.!?;:)]/.test(after)?' ':'';
  return left+text.trim()+right;
}
function chatComposer({input,invoke,openCodex,submit,showError,visible,onChange}){
  const control=onclick=>el('button',{class:'chat-control',type:'button',onclick});
  const codex=control(openCodex);
  const mic=control(()=>recording?finish():begin());
  const cancel=control(discard);
  const action=control(event=>{
    // A fast double click after a confirmed send must not interrupt the agent.
    if(mode()==='stop'&&event.detail>1)return;
    return submit(mode());
  });
  function mode(){
    if(!input.value.trim()&&running)return 'stop';
    if(input.value.trim()==='/compact')return 'compact';
    return running?'steer':'send';
  }
  composerIcon(codex,'codex','Открыть в Codex');
  composerIcon(cancel,'cancel','Отменить диктовку');
  const caption=el('span',{class:'voice-caption',role:'status'});
  const node=el('div',{class:'chat-bubble'},codex,input,caption,cancel,mic,action);
  let running=false,busy=true,recording=null,phase='',clock,observer,recipient='',ready=false;
  function paint(){
    input.readOnly=!!recording||busy;
    input.hidden=!!recording;
    caption.hidden=!recording;
    cancel.hidden=!recording;
    mic.disabled=busy||!!recording&&phase!=='recording';
    const op=mode();
    action.disabled=busy||!!recording||op!=='stop'&&(!input.value.trim()||running&&(!ready||op==='compact'));
    const label=op==='stop'?'Остановить агента':op==='steer'?'Уточнить для агента «'+recipient+'»':op==='compact'?'Сжать контекст':'Отправить сообщение';
    composerIcon(action,op==='stop'?'stop':'send',label);
    input.placeholder=running?'Уточнить для агента «'+recipient+'»':'Задать следующий вопрос';
    composerIcon(mic,recording?'done':'mic',recording?'Завершить диктовку':'Начать голосовой ввод');
  }
  const clear=()=>{
    clearInterval(clock);
    observer?.disconnect();
    window.removeEventListener('pagehide',discard);
    window.removeEventListener('zakaz-chat-hidden',discard);
    recording=null;
    phase='';
    caption.textContent='';
    paint();
    onChange();
  };
  function discard(){
    if(!recording)return;
    const {token}=recording;
    clear();
    invoke('voice_cancel',{token}).catch(showError);
    if(visible())input.focus();
  }
  async function begin(){
    if(busy||recording||!visible())return;
    const session={token:crypto.randomUUID(),start:input.selectionStart,end:input.selectionEnd};
    recording=session;
    phase='starting';
    caption.textContent='Включаем микрофон…';
    showError('');
    paint();onChange();
    observer=new MutationObserver(()=>{if(!visible())discard();});
    for(let p=node;p;p=p.parentElement)observer.observe(p,{childList:true,attributes:true,attributeFilter:['hidden','open','aria-hidden']});
    window.addEventListener('pagehide',discard);
    window.addEventListener('zakaz-chat-hidden',discard);
    try{
      const {seconds}=await invoke('voice_start',{token:session.token});
      if(recording!==session)return;
      if(!visible())return discard();
      phase='recording';paint();
      const started=Date.now();
      const tick=()=>{
        const elapsed=Math.floor((Date.now()-started)/1000);
        if(elapsed>=seconds)return finish();
        caption.textContent='Запись · '+Math.floor(elapsed/60)+':'+String(elapsed%60).padStart(2,'0');
      };
      clock=setInterval(tick,500);tick();
    }catch(e){if(recording===session){clear();showError(e);}}
  }
  async function finish(){
    if(!recording||phase!=='recording')return;
    const session=recording;
    clearInterval(clock);
    phase='recognizing';
    caption.textContent='Распознаём на Mac…';
    paint();
    try{
      const {text}=await invoke('voice_finish',{token:session.token});
      if(recording!==session||!visible())return;
      const {start,end}=session;
      const insert=dictatedText(input.value.slice(0,start),input.value.slice(end),text);
      if(input.value.length-end+start+insert.length>input.maxLength)throw new Error('Не хватает места в черновике. Сократите текст.');
      input.setRangeText(insert,start,end,'end');
      input.dispatchEvent(new Event('input',{bubbles:true}));
    }catch(e){if(recording===session)showError(e);}
    finally{
      if(recording===session){
        clear();
        if(visible())input.focus();
      }
    }
  }
  input.addEventListener('input',paint);
  input.addEventListener('keydown',event=>{
    if(event.key==='Enter'&&!event.shiftKey&&!event.altKey&&!event.isComposing&&mode()!=='stop'&&!action.disabled){
      event.preventDefault();action.click();
    }
  });
  paint();
  return {node,locked:()=>!!recording,sync(working,pending,name,activeTurn){
    running=working;busy=pending;recipient=name;ready=!!activeTurn;paint();
  }};
}
