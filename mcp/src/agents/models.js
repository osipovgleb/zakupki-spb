function agentChoice(pane,label,onselect){
  const title=el('span',{class:'model-choice-value'});
  const trigger=el('button',{type:'button',class:'btn model-choice','aria-label':label,
    'aria-haspopup':'menu','aria-expanded':'false'},title);
  let options=[],value='',menu,events;
  const currentOption=()=>options.find(([id])=>id===value);
  function close(restore=false){
    if(!menu)return;
    events.abort();
    const popup=menu;
    menu=null;popup.remove();
    trigger.setAttribute('aria-expanded','false');
    if(restore)trigger.focus({preventScroll:true});
  }
  function open(fromEnd=false){
    const items=options.map(([id,text,disabled])=>el('button',{
      type:'button',role:'menuitemradio',tabindex:'-1','aria-checked':String(id===value),disabled,
      onclick:()=>{
        close(true);
        value=id;display(text);onselect();
      }
    },text,id===value?el('span',{class:'value'},icon('check')):
      disabled?el('span',{class:'value'},'Недоступно'):null));
    const enabled=items.filter(item=>!item.disabled);
    if(!enabled.length)return;
    menu=el('div',{class:'menu model-choice-menu',role:'menu','aria-label':label},items);
    events=new AbortController();
    const {signal}=events;
    const bounds=trigger.getBoundingClientRect(),below=innerHeight-bounds.bottom-12,above=bounds.top-12;
    menu.style.width=Math.min(innerWidth-16,Math.max(bounds.width,224))+'px';
    menu.style.maxHeight=Math.max(32,below,above)+'px';
    pane.append(menu);
    const height=menu.offsetHeight;
    menu.style.top=Math.max(8,below>=height||below>=above?bounds.bottom+4:bounds.top-height-4)+'px';
    menu.style.left=Math.max(8,Math.min(bounds.left,innerWidth-menu.offsetWidth-8))+'px';
    trigger.setAttribute('aria-expanded','true');
    menu.onkeydown=event=>{
      if(event.key==='Escape'||event.key==='Tab'){
        if(event.key==='Escape'){event.preventDefault();event.stopPropagation();}
        close(true);
        return;
      }
      if(!['ArrowDown','ArrowUp','Home','End'].includes(event.key))return;
      event.preventDefault();
      const index=enabled.indexOf(document.activeElement);
      const step=event.key==='ArrowDown'?1:-1;
      const next=event.key==='Home'?0:event.key==='End'?enabled.length-1:
        (index+step+enabled.length)%enabled.length;
      enabled[next].focus();
    };
    menu.onfocusout=event=>{
      if(!menu?.contains(event.relatedTarget)&&event.relatedTarget!==trigger)close();
    };
    document.addEventListener('pointerdown',event=>{
      if(!menu.contains(event.target)&&!trigger.contains(event.target))close();
    },{capture:true,signal});
    const dialog=pane.closest('dialog');
    dialog.addEventListener('scroll',()=>close(true),{signal});
    dialog.addEventListener('close',()=>close(),{signal});
    window.addEventListener('resize',()=>close(true),{signal});
    (enabled.find(item=>item.getAttribute('aria-checked')==='true')||enabled[fromEnd?enabled.length-1:0]).focus();
  }
  trigger.onclick=()=>menu?close():open();
  trigger.onkeydown=event=>{
    if(event.key!=='ArrowDown'&&event.key!=='ArrowUp')return;
    event.preventDefault();
    if(!menu)open(event.key==='ArrowUp');
  };
  function display(text){
    title.textContent=text;
    trigger.setAttribute('aria-description',text);
  }
  return {node:trigger,get value(){return value;},get unavailable(){return !!currentOption()?.[2];},
    set(choices,selected,fallback=''){
      close();options=choices;value=selected||'';
      if(value&&!currentOption())options=[...choices,[value,value,true]];
      display(currentOption()?.[1]||fallback);
    }};
}

function agentModels({invoke,button,field,current,error,browserModels=[]}){
  const levels={none:'Без рассуждений',minimal:'Минимальное',low:'Низкое',medium:'Среднее',high:'Высокое',xhigh:'Очень высокое',max:'Максимальное',ultra:'Ультра',persistent:'Длительное'};
  const speedModes=[['default','Стандартная'],['priority','Быстрая'],['ultrafast','Супербыстрая']];
  const speedId=id=>id==='fast'?'priority':id;
  const speedTitle=(id,title)=>speedModes.find(([key])=>key===speedId(id))?.[1]||title||id;
  const describe=a=>[a.model||'По умолчанию',levels[a.options?.effort]||a.options?.effort,speedTitle(a.options?.speed)].filter(Boolean).join(' · ');
  function modelPicker(pane,onchange=()=>{}){
    const model=agentChoice(pane,'Модель Codex',()=>limits());
    const effort=agentChoice(pane,'Усилие',()=>show());
    const speed=agentChoice(pane,'Скорость',()=>show());
    const refresh=button('Обновить модели',()=>load());
    const login=button('Войти по коду',()=>load('login'),'btn primary');
    const status=el('p',{role:'status'});
    const grid=el('div',{class:'model-grid'},field('Модель Codex',model.node),
      field('Усилие',effort.node),field('Скорость',speed.node));
    const node=el('section',{class:'model-settings',hidden:!invoke&&!browserModels.length},grid,
      invoke?el('div',{class:'model-footer'},status,login,refresh):null);
    let catalog=invoke?[]:browserModels,pref={},loading=false;
    const selected=()=>!invoke&&!model.value?catalog[0]:catalog.find(m=>m.id===model.value);
    function show(){
      const m=selected();
      const invalid=!m||effort.unavailable||speed.unavailable;
      status.textContent=invalid?'Настройка недоступна. Выберите другой вариант.':
        [m.subagents===false?'У модели нет субагентов.':'',speed.value&&speed.value!=='default'?'Ускорение может быстрее расходовать лимит.':''].filter(Boolean).join(' ');
      onchange();
    }
    function limits(o={}){
      const m=selected();
      const def=m?.effort;
      effort.set([['',def?'Авто · '+(levels[def]||def):'Авто'],...(m?.efforts||[]).map(id=>[id,levels[id]||id])],o.effort);
      const advertised=new Map((m?.speeds||[]).map(tier=>[speedId(tier.id),tier.name]));
      const speeds=speedModes.map(([id,title])=>[id,title,id!=='default'&&!advertised.has(id)]);
      for(const [id,title] of advertised)if(!speedModes.some(([key])=>key===id))speeds.push([id,speedTitle(id,title)]);
      speed.set(speeds,speedId(o.speed??'default'),'Из настроек Codex');
      show();
    }
    function set(agent){
      pref=agent||{};
      if(!catalog.length)return;
      const choices=catalog.map(m=>[m.id,m.id]);
      if(!invoke)choices.unshift(['','По умолчанию']);
      model.set(choices,pref.model||(invoke?catalog[0].id:''));
      limits(pref.options);
    }
    const valid=()=>!invoke||(!loading&&!!selected()&&!effort.unavailable&&!speed.unavailable);
    function values(){
      if(catalog.length&&!valid())throw new Error('Выберите доступные модель, усилие и скорость.');
      return catalog.length?{model:model.value,options:{effort:effort.value,speed:speed.value}}:
        {model:pref.model||'',options:{effort:pref.options?.effort||'',speed:pref.options?.speed||''}};
    }
    async function load(op='status'){
      if(loading||!invoke)return;
      if(valid())pref=values();
      refresh.disabled=login.disabled=loading=true;
      grid.hidden=true;status.textContent='Получаем модели Codex…';onchange();
      catalog=[];
      try{
        const state=await invoke(op);
        if(!current(pane))return;
        login.hidden=state.signedIn;
        if(!state.signedIn){status.textContent='Войдите в Codex один раз по коду.';return;}
        catalog=state.models;
        grid.hidden=false;set(pref);
      }catch(e){status.textContent=error(e);}
      finally{refresh.disabled=login.disabled=loading=false;onchange();}
    }
    grid.hidden=Boolean(invoke);login.hidden=true;
    return {node,set,load,values,valid,selected};
  }
  return {describe,modelPicker};
}
