function agentModels({invoke,button,field,current,error}){
  const levels={none:'Без рассуждений',minimal:'Минимальное',low:'Низкое',medium:'Среднее',high:'Высокое',xhigh:'Очень высокое',max:'Максимальное',ultra:'Ультра',persistent:'Длительное'};
  const speedTitle=(id,title)=>({priority:'Быстрая',fast:'Быстрая',ultrafast:'Сверхбыстрая',default:'Стандартная'})[id]||title||id;
  const describe=a=>[a.model||'По умолчанию',levels[a.options?.effort]||a.options?.effort,speedTitle(a.options?.speed)].filter(Boolean).join(' · ');
  function modelPicker(pane,onchange=()=>{}){
    const model=invoke?el('select',{class:'field','aria-label':'Модель Codex'}):
      el('input',{class:'field','aria-label':'Модель Codex',maxlength:180,placeholder:'По умолчанию',autocomplete:'off',spellcheck:'false'});
    const effort=el('select',{class:'field'}),speed=el('select',{class:'field'});
    const refresh=button('Обновить модели',()=>load());
    const login=button('Войти по коду',()=>load('login'),'btn primary');
    const status=el('p',{role:'status'});
    const grid=el('div',{class:'model-grid'},field('Модель Codex',model),field('Усилие',effort),field('Скорость',speed));
    const node=el('section',{class:'model-settings'},grid,invoke?el('div',{class:'model-footer'},status,login,refresh):null);
    let catalog=[],pref={},loading=false;
    const selected=()=>catalog.find(m=>m.id===model.value);
    function fill(select,choices,value){
      select.replaceChildren(...choices.map(([id,title])=>new Option(title,id)));
      if(value&&!choices.some(([id])=>id===value)){
        const missing=new Option(invoke?value+' · недоступно':value,value);
        missing.disabled=Boolean(invoke);select.add(missing);
      }
      select.value=value||'';
    }
    function show(){
      const m=selected();
      const invalid=!m||effort.selectedOptions[0]?.disabled||speed.selectedOptions[0]?.disabled;
      status.textContent=invalid?'Настройка недоступна. Выберите другой вариант.':
        [m.subagents===false?'У модели нет субагентов.':'',speed.value&&speed.value!=='default'?'Ускорение может быстрее расходовать лимит.':''].filter(Boolean).join(' ');
      onchange();
    }
    function limits(o={}){
      const m=selected();
      const def=m?.effort;
      fill(effort,[['',def?'Авто · '+(levels[def]||def):'Авто'],...(m?.efforts||[]).map(id=>[id,levels[id]||id])],o.effort);
      fill(speed,[['','Из Codex'],['default','Стандартная'],...(m?.speeds||[]).filter(s=>s.id!=='default').map(s=>[s.id,speedTitle(s.id,s.name)])],o.speed);
      show();
    }
    function set(agent){
      pref=agent||{};
      if(!invoke){
        model.value=pref.model||'';
        fill(effort,[['','Авто'],...Object.entries(levels)],pref.options?.effort);
        const preset=pref.options?.speed==='fast'?'fast':'priority';
        const modes=[['','Из Codex'],['default','Стандартная'],[preset,'Быстрая'],['ultrafast','Сверхбыстрая']];
        if(pref.options?.speed&&!modes.some(([id])=>id===pref.options.speed)){
          modes.push([pref.options.speed,speedTitle(pref.options.speed)]);
        }
        fill(speed,modes,pref.options?.speed);
        return;
      }
      if(!catalog.length)return;
      fill(model,catalog.map(m=>[m.id,m.id]),pref.model||catalog[0].id);
      limits(pref.options);
    }
    const valid=()=>!invoke||(!loading&&!!selected()&&!effort.selectedOptions[0]?.disabled&&!speed.selectedOptions[0]?.disabled);
    function values(){
      if(!invoke)return {model:model.value.trim(),options:{effort:effort.value,speed:speed.value}};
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
    if(invoke){
      model.onchange=()=>limits();effort.onchange=speed.onchange=show;
    }
    return {node,set,load,values,valid,selected};
  }
  return {describe,modelPicker};
}
