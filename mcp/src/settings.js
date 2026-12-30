function settingSwitch(box){
  return el('span',{class:'switch'},box,el('span',{'aria-hidden':true}));
}

function settingToggle(label,box,count){
  return el('label',{class:'setting'},el('span',{class:'text'},label),
    count==null?null:el('small',{},String(count)),settingSwitch(box));
}

function installProcurementSettings({call,button,reload}){
  const nav=$('#settings-nav');
  const settingsPane=el('section',{class:'settings-pane procurement-settings','data-section':'procurement',hidden:true});
  const tab=button('Тендеры',()=>{if(settingsPane.hidden)load();},'ghost');
  tab.dataset.section='procurement';
  tab.prepend(icon('list'));
  nav.querySelector('[data-section="board"]').after(tab);
  nav.parentElement.append(settingsPane);
  let loading=false;
  async function load(){
    if(loading)return;
    loading=true;
    settingsPane.replaceChildren(el('p',{role:'status'},'Загрузка…'));
    try{
      const initial=await call('feed_status');
      let revision=initial.revision;
      const interval=el('input',{class:'field',type:'number',min:0,max:1440,step:1,value:initial.minutes,required:true});
      const save=el('button',{type:'submit',class:'btn primary'},'Сохранить');
      const feedback=el('p',{role:'status'});
      const form=el('form',{},
        el('label',{class:'setting'},el('span',{class:'text'},'Интервал обновления ленты, мин'),interval),
        el('div',{class:'row'},feedback,save));
      form.onsubmit=async event=>{
        event.preventDefault();
        if(save.disabled)return;
        save.disabled=true;
        feedback.textContent='';
        feedback.classList.remove('error');
        try{
          const saved=await call('feed_configure',{minutes:interval.valueAsNumber,revision});
          revision=saved.revision;
          feedback.textContent='Настройки сохранены';
          reload(true);
        }catch(error){
          feedback.classList.add('error');
          feedback.textContent=error.message;
        }finally{save.disabled=false;}
      };
      settingsPane.replaceChildren(form);
    }catch(error){
      settingsPane.replaceChildren(el('p',{class:'error',role:'alert'},error.message),button('Повторить',load));
    }finally{
      loading=false;
    }
  }
}

function installDataSettings({invoke,button,error}){
  const nav=document.getElementById('settings-nav');
  const tab=button('Данные',load,'ghost');
  tab.dataset.section='data';tab.prepend(icon('trash'));
  nav.append(tab);
  const pane=el('section',{class:'settings-pane data-settings','data-section':'data',hidden:true});
  nav.parentElement.append(pane);
  let loading=false;
  async function load(){
    if(loading)return;
    loading=true;
    pane.replaceChildren(el('h3',{},'Данные приложения'),el('p',{},'Считаем записи…'));
    try{
      const {items}=await invoke('cleanup_preview');
      const checks=new Map();
      const selected=new Set();
      const list=el('div',{class:'cleanup-list'});
      const note=el('p',{role:'status'});
      const fail=el('p',{class:'error',role:'alert'});
      const all=button('Выбрать всё',()=>{
        selected.clear();
        for(const a of items)selected.add(a.key);
        update();
      },'btn');
      const none=button('Снять выбор',()=>{selected.clear();update();},'btn');
      const clear=button('Очистить выбранное',async()=>{
        const keys=items.filter(a=>checks.get(a.key).checked).map(a=>a.key);
        if(!keys.length||loading)return;
        loading=true;clear.disabled=true;fail.textContent='';
        note.textContent='Проверьте список в окне подтверждения.';
        try{
          const result=await invoke('cleanup',{keys,counts:Object.fromEntries(items.map(a=>[a.key,a.count]))});
          if(result.cancelled){update();return;}
          sessionStorage.setItem('zakaz-cleaned',result.backup);
          location.reload();
        }catch(e){fail.textContent=error(e);update();}
        finally{loading=false;clear.disabled=false;}
      },'btn danger cleanup-confirm');
      function update(){
        const keys=new Set(selected);
        const required=new Set();
        for(const key of keys){
          for(const linked of items.find(a=>a.key===key).requires){
            keys.add(linked);required.add(linked);
          }
        }
        for(const [key,box] of checks){
          box.checked=keys.has(key);
          box.disabled=required.has(key);
        }
        clear.disabled=!keys.size;none.disabled=!keys.size;
        all.disabled=keys.size===items.length;
        clear.textContent=keys.size===items.length?'Очистить всё':'Очистить выбранное';
        note.textContent=[
          keys.size?'Выбрано разделов — '+keys.size+'.':'Отметьте разделы для очистки.',
          required.size?'Связанные данные отмечены автоматически.':'',
          keys.has('projects')?'Будут удалены все проекты, их задачи и комментарии.':'',
          keys.has('cards')&&!keys.has('projects')?'Задачи Kanzo останутся без связи с закупками.':'',
          keys.has('agents')&&!keys.has('schedules')?'Расписания сохранят свои копии инструкций и продолжат работу.':'',
          keys.has('registry')?'Реестр снова загрузится при обновлении ленты.':''
        ].filter(Boolean).join(' ');
      }
      for(const a of items){
        const box=el('input',{type:'checkbox'});
        checks.set(a.key,box);
        box.onchange=()=>{if(box.checked)selected.add(a.key);else selected.delete(a.key);update();};
        list.append(settingToggle(a.label,box,a.count));
      }
      pane.replaceChildren(el('h3',{},'Очистка данных'),
        el('p',{},'Приложение сохранит резервную копию в папке данных и перезапустит службы. Вход в Codex и его сессии сохранятся.'),
        el('div',{class:'row'},all,none),list,
        el('div',{class:'cleanup-footer'},note,fail,clear));
      update();
    }catch(e){
      pane.replaceChildren(el('p',{class:'error'},error(e)),button('Повторить',load,'btn'));
    }finally{loading=false;}
  }
  const backup=sessionStorage.getItem('zakaz-cleaned');
  if(backup){sessionStorage.removeItem('zakaz-cleaned');toast('Данные очищены. Копия в папке данных · '+backup);}
}
