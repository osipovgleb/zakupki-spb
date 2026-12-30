function installBoardFields(call){
  const boards={
    research:{title:'Исследования',icon:'search',standard:[
      ['description','Описание','.desc'],['priority','Приоритет','.prio'],['tags','Метки','.tags .tag:not(.url)'],['url','Ссылка','.tag.url'],
      ['phase','Этап исследования','.research-meta,.research-phase'],['estimate','Оценка расходов','.radar-math'],
      ['deadline','Цена тендера и срок','.feed-sub'],['risks','Риски','.r-risk'],['next','Следующий шаг','.r-next'],
      ['agents','Исполнители','.team-crew']]},
    notes:{title:'Мои заметки',icon:'rename',standard:[
      ['reminder','Напоминание','.note-date'],['purchases','Связанные закупки','.note-purchase']]},
    purchases:{title:'Закупки',icon:'catalog-purchases',standard:[
      ['description','Описание','.desc'],['priority','Приоритет','.prio'],['tags','Метки','.tags .tag:not(.url)'],['url','Ссылка','.tag.url'],
      ['stage','Статус закупки','.purchase-stage'],['amount','Цена и дата доставки','.feed-sub']]}
  };
  const kinds={text:'Текст',number:'Число',date:'Дата',checkbox:'Да / нет',url:'Ссылка'};
  const button=(title,onclick,className='btn')=>el('button',{type:'button',class:className,onclick},title);
  const hint=message=>el('p',{role:'status'},message);
  const checkbox=(title,checked)=>el('input',{type:'checkbox','aria-label':title,checked});
  const report=(status,error)=>{status.classList.add('error');status.textContent=error.message;};
  let layouts={}, loading;
  function readLayouts(){
    loading??=call('board_field_layouts').then(data=>layouts=data).finally(()=>loading=null);
    return loading;
  }
  function redraw(){
    if(state.board)renderColumns();
  }
  function decorate(card,board,record){
    const layout=layouts[board];
    if(!layout)return;
    for(const [id,,selector] of boards[board].standard){
      if(layout.hidden.includes(id))card.querySelectorAll(selector).forEach(node=>node.remove());
    }
    if(!record||!layout.fields.some(field=>field.visible))return;
    const details=el('div',{class:'board-field-summary',hidden:true});
    card.append(details);
    queued.push({details,board,record:String(record)});
    if(queued.length===1)queueMicrotask(paint);
  }
  const queued=[];
  async function paint(){
    const pending=queued.splice(0);
    for(const board of Object.keys(boards)){
      const visible=pending.filter(entry=>entry.board===board&&entry.details.isConnected);
      const records=Array.from(new Set(visible.map(entry=>entry.record)));
      for(let from=0;from<records.length;from+=100){
        const batch=records.slice(from,from+100);
        try{
          const {fields,entries}=await call('board_field_values',{board,records:batch});
          for(const {record,details} of visible.filter(entry=>batch.includes(entry.record))){
            if(!details.isConnected)continue;
            const values=entries[record]?.values||{};
            for(const field of fields){
              if(!field.visible||!Object.hasOwn(values,field.id))continue;
              const value=values[field.id];
              const text=field.kind==='checkbox'?(value?'Да':'Нет'):
                field.kind==='date'?value.split('-').reverse().join('.'):
                field.kind==='number'?value.toLocaleString('ru-RU',{maximumFractionDigits:10}):value;
              const description=field.title+' · '+text;
              details.append(el('span',{class:'tag',title:description},description));
            }
            details.hidden=!details.childElementCount;
          }
        }catch(error){
          for(const entry of visible)entry.details.remove();
          toast(error.message);
          break;
        }
      }
    }
  }
  function readValue(field,control){
    if(field.kind==='number')return control.valueAsNumber;
    if(field.kind==='checkbox')return control.value==='yes';
    return control.value.trim();
  }
  async function editor(pane,board,id){
    if(!id)return;
    try{
      if(!layouts[board])await readLayouts();
      if(!pane.isConnected||!layouts[board].fields.length)return;
      const record=String(id);
      const {fields,entries}=await call('board_field_values',{board,records:[record]});
      if(!pane.isConnected||!fields.length)return;
      let revision=entries[record]?.revision||0;
      const values=entries[record]?.values||{};
      const form=el('form',{class:'board-field-editor'});
      for(const field of fields){
        const value=values[field.id];
        const control=field.kind==='checkbox'
          ?el('select',{class:'field'},new Option('—',''),new Option('Да','yes'),new Option('Нет','no'))
          :el('input',{class:'field',type:field.kind,step:field.kind==='number'?'any':null,maxlength:1000});
        control.name=field.id;
        control.value=field.kind==='checkbox'?(value==null?'':value?'yes':'no'):value??'';
        form.append(el('label',{},field.title,control));
      }
      const status=hint('');
      const save=el('button',{type:'submit',class:'btn primary'},'Сохранить поля');
      form.append(el('div',{class:'entity-actions'},status,save));
      form.onsubmit=async event=>{
        event.preventDefault();
        save.disabled=true;status.textContent='';status.classList.remove('error');
        try{
          const values=Object.fromEntries(fields.map(field=>[field,form.elements.namedItem(field.id)])
            .filter(([,input])=>input.value.trim()).map(([field,input])=>[field.id,readValue(field,input)]));
          const saved=await call('board_field_values_save',{board,record,entry:{revision,values}});
          revision=saved.revision;status.textContent='Поля сохранены';redraw();
        }catch(error){report(status,error);}
        finally{save.disabled=false;}
      };
      pane.append(el('details',{class:'card-field-details'},el('summary',{},'Поля карточки'),form));
    }catch(error){if(pane.isConnected)toast(error.message);}
  }
  function addSetting(board,{title,icon:art,standard}){
    const nav=$('#settings-nav');
    const section='fields-'+board;
    const pane=el('section',{class:'settings-pane board-field-settings','data-section':section,hidden:true});
    nav.append(el('button',{type:'button',class:'ghost','data-section':section,onclick:load},icon(art),title));
    nav.parentElement.append(pane);
    let ticket=0;
    async function load(){
      const current=++ticket;
      pane.replaceChildren(hint('Загрузка…'));
      try{
        const data=await readLayouts();
        if(current===ticket)draw(data[board]);
      }catch(error){if(current===ticket){const status=hint('');report(status,error);pane.replaceChildren(status,button('Повторить',load));}}
    }
    function draw(layout){
      const form=el('form',{}), list=el('div',{class:'board-field-list'});
      const standardControls=standard.map(([id,name])=>{
        const input=checkbox(name,!layout.hidden.includes(id));
        form.append(settingToggle(name,input));
        return {id,input};
      });
      const rows=layout.fields.map(field=>{
        const name=el('input',{type:'text',class:'field',required:true,maxlength:80,value:field.title,
          'aria-label':'Название поля'});
        const type=el('span',{class:'board-field-kind'},kinds[field.kind]);
        const visible=checkbox('Показывать поле «'+field.title+'» на карточке',field.visible);
        list.append(el('div',{class:'board-field-row'},name,type,settingSwitch(visible)));
        return {field,name,visible};
      });
      if(rows.length)form.append(list);
      const status=hint('');
      const save=el('button',{type:'submit',class:'btn primary'},'Сохранить');
      form.append(el('div',{class:'row'},status,save));
      pane.replaceChildren(form);
      form.onsubmit=async event=>{
        event.preventDefault();save.disabled=true;status.textContent='';status.classList.remove('error');
        try{
          const next={revision:layout.revision,
            hidden:standardControls.filter(({input})=>!input.checked).map(({id})=>id),
            fields:rows.map(({field,name,visible})=>({...field,title:name.value.trim(),visible:visible.checked}))};
          const saved=await call('board_field_layout_save',{board,layout:next});
          layouts[board]=saved;
          if(form.isConnected){draw(saved);pane.querySelector('[role=status]').textContent='Настройки сохранены';}
          redraw();
        }catch(error){report(status,error);}
        finally{save.disabled=false;}
      };
    }
  }
  for(const [board,properties] of Object.entries(boards))addSetting(board,properties);
  readLayouts().then(redraw).catch(error=>toast(error.message));
  return {decorate,editor};
}
