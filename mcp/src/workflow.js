// Board labels describe work. Research phases remain available in the journal.
const studyLabels={todo:'Исследование',doing:'Нужен ответ',review:'На одобрении',approved:'Одобрено',
  transferred:'Ушло в работу',done:'Готово',archive:'Архив'};
const orderLabels={todo:'План',doing:'К закупке',review:'Заказано',done:'Получено',archive:'Архив'};
const decisions={research:'Исследование',approved:'Одобрено',submitted:'Заявка подана',won:'Выиграли',executing:'Исполняем',
  completed:'Готово',rejected:'Отклонено',unviable:'Нецелесообразно',expired:'Срок истёк',cancelled:'Отменено заказчиком',
  lost:'Не выиграли',archived:'В архиве',restore:'Вернуть',revisit:'Вернуть на проверку'};
const orderStates={planned:'План',waiting:'До победы',to_buy:'К закупке',ordered:'Заказано',received:'Получено',cancelled:'Отменено',removed:'Убрано из плана'};
const personalStates={done:'Готово',inbox:'К выполнению',later:'Позже',cancelled:'Отменено'};
function placementStatus(b){return b.archived?'Архив':b.status?tr(b.status):'На доске';}
function studyColumn(r){
  if(r.archived)return 'archive';
  if(r.column&&Object.hasOwn(studyLabels,r.column))return r.column;
  if(r.workflow==='completed')return 'done';
  if(r.destination||['submitted','won','executing'].includes(r.workflow))return 'transferred';
  if(r.workflow==='approved')return 'approved';
  if(r.waiting||r.manual_wait)return 'doing';
  return r.phase==='ready'?'review':'todo';
}
function archiveLabel(r){
  return ['unviable','rejected','lost','cancelled','expired'].includes(r.workflow)?'Архив · '+decisions[r.workflow]:'В архиве';
}
function studyLabel(r){return studyLabels[studyColumn(r)];}
function roiHue(roi){return Number.isFinite(roi)?Math.min(100,Math.max(0,roi))*1.3:null;}
function studyReturn(r){
  if(Number.isFinite(r.forecast?.roi))return {roi:r.forecast.roi,preliminary:false};
  const e=r.estimate;
  if(e?.total>0&&e.priced===e.total&&!e.overhead_included&&e.bid_kopecks>0&&e.cost_kopecks>0)
    return {roi:(e.bid_kopecks-e.cost_kopecks)*100/e.cost_kopecks,preliminary:true};
  return null;
}
const stepLabels={
  task:'Добавлена личная задача',question:'Нужен ответ владельца',answer:'Задача выполнена',
  error:'Не удалось запустить агента',working:'Агент начал работу',package_start:'После одобрения агент готовит пакет',
  answer_start:'Агент продолжил после ответа',chat_working:'Продолжение в чате',chat_ready:'Ответ агента готов',
  chat_question:'Агент задал вопрос',chat_error:'Работа агента прервана',transfer:'Передано на доску',move:'Перенесено в колонку'
};
function currentStep(r){
  if(r.archived)return archiveLabel(r);
  if(r.workflow==='completed')return 'Исполнение завершено';
  if(r.waiting)return 'Нужен ваш ответ в «Моих задачах»';
  if(r.followup_error)return 'Не удалось запустить агента';
  if(r.followup)return r.followup==='package'?'Подготовка заявки в очереди':'Продолжение в очереди';
  const last=r.events?.find(e=>e.kind.startsWith('chat_')||['working','package_start','answer_start'].includes(e.kind));
  if(['working','chat_working','answer_start','package_start'].includes(last?.kind))return 'Агент работает';
  if(last?.revision===r.revision&&last.kind==='chat_error')return 'Работа прервана · откройте чат';
  if(last?.revision===r.revision&&last.kind==='chat_question')return 'В чате есть вопрос';
  if(r.workflow==='approved')return r.package?'Проверьте пакет заявки':'Ожидается пакет заявки';
  if(r.workflow==='submitted')return 'Ждём результата тендера';
  if(r.workflow==='won'||r.workflow==='executing')return 'Исполнение договора';
  if(r.phase==='ready')return 'Решение об участии за вами';
  if(last?.revision===r.revision&&last.kind==='chat_ready')return 'Проверка не завершена';
  return r.phase==='queued'?'В очереди на исследование':'Исследование';
}
// Timestamps can coincide, so use the journal revision and the event sequence.
function studyTimeline(r){
  const byRevision=new Map();
  for(const e of r.events||[]){
    if(!byRevision.has(e.revision))byRevision.set(e.revision,[]);
    byRevision.get(e.revision).push(e);
  }
  return r.history.flatMap(entry=>[...(byRevision.get(entry.revision)||[]),entry]);
}
function decisionCommand(input){
  const text=input.trim().toLowerCase().replace(/[.!]$/,'');
  if(['участвуем','одобряю','одобряю участие'].includes(text))return 'approved';
  if(['отклоняю','отклонить тендер'].includes(text))return 'rejected';
  if(['в архив','закрывай, неинтересно'].includes(text))return 'archived';
  return null;
}
function tenderMatch(r,q){
  const fold=s=>s.toLowerCase().replace(/ё/g,'е').replace(/№\s*(?=\d)/g,'');
  const s=fold([r.id,r.number,r.title,r.customer,r.source_key?.split('estore:')[1]].join(' '));
  return !!q.trim()&&fold(q).trim().split(/\s+/).every(w=>s.includes(w));
}
// Kanzo builds collapse buttons only for backlog and done. Give every other
// header the same controls before Kanzo lays out its 48px and 1fr tracks.
function installColumnFolding(board){
  const layout=showCollapsed,legacy=isCollapsed;
  const key=status=>'zakaz.'+board()+'.collapsed.'+status;
  const session=new Map();
  isCollapsed=status=>{
    const id=key(status);
    const value=session.get(id)??localStorageGet(id);
    if(value!=null)return value==='1';
    return board()!=='notes'&&(status==='backlog'||status==='done')&&legacy(status);
  };
  setCollapsed=(status,collapsed)=>{
    const id=key(status),value=collapsed?'1':'0';
    session.set(id,value);
    localStorageSet(id,value);
    showCollapsed();
    const col=Array.from(document.querySelectorAll('#columns > .column')).find(c=>c.dataset.status===status);
    col?.scrollIntoView({block:'nearest',inline:'nearest'});
  };
  showCollapsed=()=>{
    const columns=document.querySelectorAll('#columns > .column');
    for(const col of columns){
      if(col.querySelector('.collapse'))continue;
      const {status}=col.dataset;
      const toggle=el('button',{type:'button',class:'collapse',onclick:e=>{
        e.stopPropagation();
        setCollapsed(status,!isCollapsed(status));
      }});
      col.querySelector('h2').append(toggle);
      col.addEventListener('click',()=>{if(isCollapsed(status))setCollapsed(status,false);});
    }
    layout();
    for(const col of columns)columnToggleLabel(col);
  };
  showCollapsed();
}
function columnToggleLabel(col,label){
  const heading=col.querySelector('h2');
  const text=Array.from(heading.childNodes).find(n=>n.nodeType===3&&n.textContent.trim());
  if(label&&text)text.textContent=label;
  const toggle=heading.querySelector('.collapse');
  if(toggle&&text){
    const expanded=!col.classList.contains('collapsed');
    toggle.title=(expanded?'Свернуть':'Развернуть')+' · '+text.textContent.trim();
    toggle.setAttribute('aria-label',toggle.title);
    toggle.setAttribute('aria-expanded',String(expanded));
  }
}
function boardTitles(labels){
  for(const col of document.querySelectorAll('#columns .column')){
    columnToggleLabel(col,labels[col.dataset.status]);
  }
  if(document.querySelector('#list-group')?.value==='status'){
    for(const h of document.querySelectorAll('#list h2')){
      const text=Array.from(h.childNodes).find(n=>n.nodeType===3&&n.textContent.trim());
      const name=text&&labels[text.textContent.trim()];
      if(name)text.textContent=name;
    }
  }
  for(const option of document.querySelectorAll('#bulk-status option')){
    const label=labels[option.value];
    if(label){option.dataset.boardTitle=label;if(option.textContent!==label)option.textContent=label;}
  }
}
function installLifecycle({call,brief,pane,button,actions,label,select,dialog,msg,refresh,inspect,cents,projects,openPersonal}){
  const personal=async(op,data)=>{
    try{return await brief.personal(op,data);}catch(e){throw new Error(e.message||String(e));}
  };
  const act=(name,run,cls='btn')=>button(name,async e=>{
    e.stopPropagation();
    const node=e.currentTarget;
    if(node.disabled)return;
    node.disabled=true;
    try{await run();}catch(err){if(dialog.open)msg(err.message||String(err));else toast(err.message||String(err));}
    finally{node.disabled=false;}
  },cls);
  const field=(value='',type='text',required=false)=>el('input',{class:'field',type,required,value:value??''});
  const text=(value='',rows=3)=>el('textarea',{class:'field',rows},value||'');
  const amount=v=>v==null?'':(v/100).toFixed(2);
  function kopecks(control){
    const raw=control.value.trim().replace(',','.');
    if(!raw)return null;
    if(!/^\d+(\.\d{1,2})?$/.test(raw))throw new Error('Введите сумму с точностью до копейки');
    const [a,b='']=raw.split('.');
    const n=Number(a+b.padEnd(2,'0'));
    if(!Number.isSafeInteger(n))throw new Error('Слишком большая сумма');
    return n;
  }
  function form(title,fields,run){
    const box=pane(title);
    const save=el('button',{type:'submit',class:'btn primary'},'Сохранить');
    const form=el('form',{class:'flow-form'},...fields,actions(save));
    box.append(form);
    form.onsubmit=async e=>{
      e.preventDefault();if(save.disabled)return;
      save.disabled=true;
      try{const saved=await run();if(box.isConnected)dialog.close();if(saved?.kanzo_warning)toast(saved.kanzo_warning);await refresh();}
      catch(error){msg(error.message||String(error));}finally{save.disabled=false;}
    };
  }
  async function transition(r,action,reason=''){
    const saved=await personal('tender_decide',{id:r.id,revision:r.revision,action,reason});
    if(dialog.open)dialog.close();
    if(saved.archived&&state.task)closeTask();
    let warning='';
    if(action==='completed'){
      const task=r.links?.find(link=>link.project==='zakupki')?.task;
      if(task)try{await api('PATCH','/tasks/'+task,{status:'done'},'local');}
      catch(error){warning='Исполнение завершено. Не удалось обновить доску · '+error.message;}
    }
    await refresh();
    if(warning){toast(warning);return saved;}
    toast(action==='approved'?'Участие одобрено · подготовка заявки':action==='restore'?'Тендер возвращён из архива':decisions[action]);
    return saved;
  }
  function rationale(r,action){
    const reason=text('',4);
    reason.required=['completed','unviable'].includes(action);
    form(decisions[action],[el('strong',{},r.title),label(action==='completed'?'Фактический результат':'Причина',reason)],
      ()=>transition(r,action,reason.value.trim()));
  }
  function editLine(r,c={}){
    const plan=c.plan||{};
    const title=field(c.title,'text',true),purchase=purchaseFields(c);
    const delivery=field(c.delivery_date,'date'),details=text(c.decision),alternatives=text(plan.alternatives);
    const line=plan.line||crypto.randomUUID();
    form(c.id?'Изменить позицию':'Добавить позицию',[
      el('small',{},'Тендер '+(r.number||r.id)+' · '+r.title),label('Что купить',title),purchase.fields,
      label('Дата доставки',delivery),label('Примечание',details),label('Альтернативы',alternatives)
    ],()=>call('tender_item',{id:r.id,line,revision:c.revision||0,title:title.value.trim(),...purchase.read(),
      delivery_date:delivery.value||null,details:details.value,alternatives:alternatives.value}));
  }
  function estimate(r){
    const lines=r.related_purchases.filter(c=>c.plan);
    const sum=lines.reduce((n,c)=>n+(c.price_kopecks||0),0);
    const e=r.estimate;
    const offer=field(amount(e?.bid_kopecks),'text',true),extra=field(amount(e?Math.max(0,e.cost_kopecks-sum):null),'text',true);
    const total=field(e?.total||1,'number',true),priced=field(e?.priced||0,'number',true);
    const done=el('input',{type:'checkbox',checked:e?.overhead_included});
    const notes=text('',2);
    form('Расчёт участия',[label('Цена нашей оферты, ₽',offer),
      lines.length?el('p',{},'План закупок · '+cents(sum)+' · оценено '+lines.filter(c=>c.price_kopecks!=null).length+' из '+lines.length):
      el('div',{class:'flow-pair'},label('Всего позиций',total),label('Оценено',priced)),
      label(lines.length?'Остальные расходы, ₽':'Все расходы, ₽',extra),label('Все расходы учтены',done),label('Обоснование',notes)
    ],()=>call('research_update',{id:r.id,revision:r.revision,phase:done.checked?'ready':'checking',note:notes.value.trim()||'Расчёт обновлён вручную',
      next_action:done.checked?'Решить, участвовать ли':'Проверить состав и расходы',estimate:{total:lines.length||Number(total.value),
        priced:lines.length?lines.filter(c=>c.price_kopecks!=null).length:Number(priced.value),bid_kopecks:kopecks(offer),
        cost_kopecks:sum+kopecks(extra),overhead_included:done.checked}}));
  }
  function addTask(r,blocking=false){
    const task=text(),when=field('','datetime-local'),block=el('input',{type:'checkbox'}),priority=el('input',{type:'checkbox'});
    const key=crypto.randomUUID();task.required=true;block.checked=blocking;
    form('Моя задача',[el('small',{},r.title),label('Действие',task),label('Срок по Москве',when),label('Высокий приоритет',priority),label('Продолжить с агентом после выполнения',block)],
      ()=>call('personal_task',{id:r.id,key,text:task.value.trim(),priority:priority.checked?'high':'normal',reminder:when.value||null,blocking:block.checked}));
  }
  function packet(r){
    const draft=text(r.package?.draft,12);
    const files=field(r.package?.documents?.join(', '));
    form('Пакет заявки',[label('Черновик и перечень приложений',draft),label('Номера документов через запятую',files)],
      ()=>call('bid_package',{id:r.id,revision:r.revision,draft:draft.value,documents:files.value.trim()?files.value.trim().split(/[,\s]+/).map(Number):[]}));
  }
  function controls(r){
    const buttons=[];
    const add=(title,action,reason=false)=>buttons.push(act(title,()=>reason?rationale(r,action):transition(r,action),!buttons.length?'btn primary':'btn'));
    switch(r.workflow||'research'){
      case 'research':
        if(r.phase==='ready'&&!r.waiting)add('Одобрить участие','approved');
        buttons.push(act('Расчёт',()=>estimate(r)));
        add('Отклонить','rejected',true);add('Нецелесообразно','unviable',true);break;
      case 'approved':
        buttons.push(act('Пакет заявки',()=>packet(r)));
        add('Заявка подана','submitted');add('На проверку','revisit');break;
      case 'submitted':add('Подтвердить победу','won');add('Не выиграли','lost',true);break;
      case 'won':add('Начать исполнение','executing');add('Завершить исполнение','completed',true);break;
      case 'executing':add('Завершить исполнение','completed',true);break;
    }
    const list=[['','Закрыть…'],['archived','В архив']];
    if(r.workflow!=='completed')list.push(['cancelled','Отменено заказчиком']);
    if(!r.workflow||['approved','research'].includes(r.workflow))list.push(['expired','Срок истёк']);
    const close=select('Закрыть тендер',list);
    close.onchange=()=>{if(close.value)rationale(r,close.value);close.value='';};
    return actions(...buttons,close);
  }
  function connections(box,r){
    if(r.followup_error)box.append(el('p',{class:'urgent'},'Агент не запущен · '+r.followup_error));
    if(r.package){
      const download=act('Скачать черновик',()=>{
        const a=el('a',{download:'Заявка-'+r.id+'.txt',href:URL.createObjectURL(new Blob([r.package.draft],{type:'text/plain;charset=utf-8'}))});
        a.click();setTimeout(()=>URL.revokeObjectURL(a.href),1000);
      });
      box.append(el('details',{class:'flow-package'},el('summary',{},'Пакет заявки'),
        el('p',{},r.package.draft),actions(download,...r.package.documents.map(n=>el('a',{href:'/contracts/file/'+n,target:'_blank',rel:'noopener'},'Документ № '+n)))));
    }
    if(r.personal_tasks.length)box.append(el('h4',{},'Мои задачи · '+r.personal_tasks.length));
    for(const task of r.personal_tasks){
      box.append(catalogResult(icon('human'),taskHeadline(task),[task.priority==='high'?'Важно':'',task.reminder?.replace('T',' '),task.blocking&&task.state!=='done'?'Нужен ответ':''].filter(Boolean).join(' · '),
        (task.archived?'Архив · ':'')+personalStates[task.original_state],()=>openPersonal(task.note)));
    }
    if(!r.archived)box.append(actions(act('Добавить задачу',()=>addTask(r))));
    if(r.placements.length){
      box.append(el('h4',{},'Тематические доски'));
      for(const b of r.placements)box.append(catalogResult(icon('board'),projects().find(p=>p.slug===b.project)?.name||b.project,
        b.project===r.destination?'Основная доска':'',placementStatus(b),()=>{if(dialog.open)dialog.close();setProject(b.project,'local');}));
    }
  }
  async function order(item,status){
    await personal('order_status',{id:item.plan.tender,related:item.id,revision:item.revision,status});
    if(dialog.open)dialog.close();
    await refresh();
  }
  function lineActions(r,c){
    const status=c.plan.status;
    if(c.archived||r.archived)return null;
    const initial=!r.workflow||r.workflow==='research';
    const buttons=[];
    if(initial||status==='to_buy')buttons.push(act('Изменить',()=>editLine(r,c)));
    if(initial)buttons.push(act('Убрать из плана',()=>order(c,'removed')));
    if(status==='to_buy')buttons.push(act('Отметить заказанной',()=>order(c,'ordered')));
    if(status==='ordered')buttons.push(act('Отметить полученной',()=>order(c,'received')));
    return actions(...buttons);
  }
  return {act,personal,addTask,estimate,controls,connections,editLine,lineActions,transition,rationale,order};
}
