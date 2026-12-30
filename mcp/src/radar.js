// Active registry rows are disposable. Only an explicit save or research request
// promotes one to a purchase with a shared task and journal.
function installRadar({call,dialog,body,open,msg,catalog,brief,boardFields,initial}) {
  const phases = {queued:'В очереди',specs:'Изучение ТЗ',pricing:'Поиск цен',checking:'Проверка',not_recommended:'Рекомендация · не участвовать',ready:'На одобрении'};
  const button=(text,onclick,cls='btn')=>el('button',{type:'button',class:cls,onclick},text);
  const label=(s,control)=>el('label',{},s,control);
  const money=n=>Number(n).toLocaleString('ru-RU',{maximumFractionDigits:2})+' ₽';
  const cents=n=>money(n/100);
  const percent=n=>n.toLocaleString('ru-RU',{maximumFractionDigits:1})+'%';
  const at=s=>Date.parse(s+':00+03:00');
  const local=(time,date=false)=>new Date(time).toLocaleString('ru-RU',{timeZone:'Europe/Moscow',...(date?{day:'2-digit',month:'2-digit'}:{}),hour:'2-digit',minute:'2-digit'});
  const key=r=>({id:r.id});
  const primary=r=>r.links?.find(l=>l.project==='zakupki')?.task;
  const projectList=()=>state.board?.projects||[];
  const select=(title,options,value)=>{
    const field=el('select',{class:'field','aria-label':title});
    for(const [k,v] of options)field.add(new Option(v,k));
    if(value!=null)field.value=value;
    return field;
  };
  const actions=(...children)=>el('div',{class:'entity-actions'},...children);
  function pane(title){
    open(title);
    const box=el('div',{class:'entity-pane radar-detail'});
    body.append(box);return box;
  }
  const here=node=>node.isConnected&&dialog.open;
  const link=(name,url)=>/^https?:\/\//i.test(url||'')?el('a',{href:url,target:'_blank',rel:'noopener noreferrer'},name):null;
  const main=$('main'), side=$('#entities');
  const root=el('section',{id:'radar',hidden:true});
  const feedButton=button('Тендеры',()=>show('feed'),'ghost');
  const labButton=button('Исследования',()=>show('kanban'),'ghost builtin-board');
  const purchasesButton=button('Закупки',openPurchases,'ghost builtin-board');
  const purchasesCount=el('small',{class:'count','aria-hidden':'true'});
  purchasesButton.prepend(icon('catalog-purchases'));purchasesButton.append(purchasesCount);
  purchasesButton.title='Открыть доску «Закупки»';
  feedButton.prepend(icon('list'));labButton.prepend(icon('search'));
  labButton.title='Очередь и ход проверки тендеров';
  labButton.classList.add('research-drop');
  const researchCount=el('small',{class:'count','aria-hidden':true});
  labButton.append(researchCount);
  side.prepend(feedButton);main.append(root);
  const heading=el('h1',{}), count=el('span',{class:'sub'});
  const syncLabel=el('span',{},'Обновить');
  const stamp=el('time',{class:'feed-stamp',hidden:true,'aria-hidden':'true'});
  const sync=button('',async()=>{
    sync.disabled=true;
    try{await call('feed_refresh');await reload();}
    catch(e){toast(e.message);sync.disabled=false;}
  },'btn feed-sync');
  ICONS.refresh??='<path d="M3 12a9 9 0 0 1 15.7-6L21 8m0-5v5h-5M21 12a9 9 0 0 1-15.7 6L3 16m0 5v-5h5"/>';
  sync.append(icon('refresh'),syncLabel);
  const refresh=el('div',{class:'feed-refresh'},stamp,sync);
  const search=el('input',{class:'workspace-filter',type:'search',placeholder:'Поиск по тендерам',
    'aria-label':'Поиск в ленте',autocomplete:'off',spellcheck:'false'});
  const columns=button('Столбцы',()=>table.edit(),'btn feed-columns');
  ICONS.exclude='<path d="M3 4h18v4H3zM5 8v12h14V8m-10 4h6"/>';
  ICONS.restoreTender='<path d="M9 5 4 10l5 5M4 10h10a6 6 0 0 1 6 6v3"/>';
  let archived=false;
  const archiveCount=el('span',{});
  const archiveFilter=button('',()=>{
    archived=!archived;
    drawer.close();
    archiveFilter.setAttribute('aria-pressed',String(archived));
    heading.textContent=archived?'Архив тендеров':'Тендеры';
    refilter();
  },'btn feed-archive');
  archiveFilter.append(icon('exclude'),'Архив',archiveCount);
  archiveFilter.setAttribute('aria-pressed','false');
  archiveFilter.title='Открыть архив тендеров';
  columns.prepend(icon('board'));
  columns.title='Настроить столбцы таблицы';
  const resetFilters=button('Сбросить фильтры',()=>{
    table.clearFilters();search.focus({preventScroll:true});
  });
  const boardNote=el('div',{id:'research-note',hidden:true,role:'status'});
  $('main > header').after(boardNote);
  const container=el('div',{class:'radar-content'});
  const head=el('header',{},el('div',{class:'info'},heading,count),refresh);
  const filters=el('div',{class:'radar-filters'},search,resetFilters,archiveFilter,columns);
  const problem=el('div',{class:'radar-problem',hidden:true});
  root.append(head,filters,problem,container);
  let mode=null, snapshot={}, refreshing=false, records=[], data=[], timer, token=0,limit=40;
  let previous='',lastSearch='';
  let researchMap=researchIndex([]), savedDone=false;
  let index=new Map();
  const entryFor=row=>index.get('estore:'+row.id);
  const recordFor=row=>entryFor(row)?.record;
  const enqueueing=new Set();
  const archiving=new Set();
  function archive(row,busy=false){
    const restore=!!row.excluded;
    const action=button('',async()=>{
      if(archiving.has(row.id)||enqueueing.has(row.id))return;
      archiving.add(row.id);action.disabled=true;
      try{
        const r=recordFor(row);
        if(r)await flow.personal('tender_decide',{id:r.id,revision:r.revision,action:restore?'restore':'archived'});
        else await call('feed_exclude',{id:row.id,excluded:!restore});
        await team.refreshNotes();
        if(drawer.id()===row.id)drawer.close();
        if(mode==='feed')await reload(true);
        toast(restore?'Тендер возвращён из архива':'Тендер в архиве');
      }catch(e){toast(e.message);}
      finally{archiving.delete(row.id);action.disabled=false;}
    },restore?'btn feed-restore':'ghost feed-exclude');
    action.disabled=busy||archiving.has(row.id);
    action.append(icon(restore?'restoreTender':'exclude'));
    if(restore)action.append('Вернуть');
    action.title=restore?'Вернуть из архива':'В архив вместе с задачами и закупками';
    action.setAttribute('aria-label',action.title+' · '+row.number);
    return action;
  }
  const drawer=installRegistryDrawer({call,root,container,button,link,money,at,local,
    save:chooseDestination,archive});
  async function openResearch(row,control){
    if(enqueueing.has(row.id)||archiving.has(row.id)||row.excluded)return;
    const entry=entryFor(row);
    if(entry?.record)return showResearchCard(entry.record,entry.task);
    enqueueing.add(row.id);
    const restoreFocus=document.activeElement===control;
    control.disabled=true;
    control.textContent='Добавляем…';
    try{
      const saved=await call('research_enqueue',{id:row.id,from_feed:true});
      function rememberRow(record){
        const current=entryFor(row);
        if(!current?.record||current.record.revision<=record.revision){
          index.set('estore:'+row.id,{...current,record});
        }
      }
      rememberRow(saved);
      if(saved.kanzo_warning)return toast(saved.kanzo_warning);
      if(!saved.created)return showResearchCard(saved,saved.task);
      control.textContent='Запускаем…';
      try{
        const result=await brief.startResearch(saved);
        if(result.record)rememberRow(result.record);
        toast(result.warning||'Проверку начал агент «'+result.agent+'»');
      }catch(e){
        toast('Тендер в очереди. '+(e.message||String(e)));
      }
    }catch(e){toast(e.message);}
    finally{
      enqueueing.delete(row.id);
      if(mode==='feed'&&!purchaseDragging()&&!table.isDragging()){
        const restore=restoreFocus&&[control,document.body].includes(document.activeElement);
        draw();
        if(restore)container.querySelector(`[data-research-id="${CSS.escape(row.id)}"]`)?.focus({preventScroll:true});
      }
      if(mode)reload();else refreshLinks().catch(e=>toast(e.message));
    }
  }
  function showResearchCard(record,linkedTask){
    const task=primary(record)||linkedTask||record.task;
    if(dialog.open)dialog.close();
    catalog.leave();
    if(record.destination&&record.links.some(l=>l.project===record.destination)){
      leave();
      setProject(record.destination,'local');
    }else if(record.archived||record.in_research!==false)show('kanban');
    else if(record.purchase_stage!=='skipped')openPurchases();
    return task?openTask(task):inspect(record);
  }
  const table=installFeedTable({call,open,body,dialog,button,container,drawer,phases,stageTitle:catalog.stageTitle,recordFor,at,local,money,
    act:openResearch,archive,activity:r=>team.activity(r),isEnqueueing:row=>enqueueing.has(row.id),
    msg,redraw:refilter,apply:()=>{if(mode==='feed')reload(true);}});
  const fallbackFilter=table.filterButton('max_sum','Цена и оферты');
  filters.insertBefore(fallbackFilter,resetFilters);
  // Let Kanzo build both columns and list rows. Its drop, edit, selection and
  // bulk actions continue to operate on real task IDs. Never filter the cached
  // board in place: other boards need all the tasks.
  // A suffix preserves Kanzo's project/task routing and cannot collide with
  // a user-created project named "research".
  const nativeHash=updateHash;
  updateHash=()=>{
    if(mode!=='kanban')return nativeHash();
    const hash='#all/'+(state.task?state.task+'/':'')+'research';
    if(location.hash!==hash)history.replaceState(null,'',hash);
  };
  const nativeProject=setProject, nativeColumns=renderColumns, nativeCard=card;
  const flow=installLifecycle({call,brief,pane,button,actions,label,select,dialog,msg,inspect,cents,projects:projectList,
    openPersonal:id=>team.openPersonal(id),refresh:async()=>{
      await refreshLinks();
      if(mode!=='kanban')await loadBoard();
      await team.refreshNotes();
      if(studyTask&&researchMap.byTask.has(studyTask))await refreshStudy();
    }});
  brief.decide=flow.transition;
  brief.tenderFor=task=>researchMap.byTask.get(task);
  brief.parentTerms=id=>records.filter(r=>r.id===id||r.related_ids?.includes(id)).flatMap(r=>[r.number,r.id,r.title,r.customer,r.source_key?.split('estore:')[1]]);
  const baseApi=api;
  api=async(method,path,payload,board)=>{
    const move=/^\/tasks\/(\d+)\/move$/.exec(path);
    if(method==='GET'&&path.startsWith('/board?')&&(board||state.on)==='local'){
      const url=new URL(path,location.href),query=url.searchParams.get('q')||'';
      const matches=records.filter(r=>tenderMatch(r,query));
      const [data,archive]=await Promise.all([baseApi(method,path,payload,board),call('archive_list')]);
      if(matches.length){
        url.searchParams.delete('q');
        const all=await baseApi(method,url.pathname+url.search,payload,board);
        const ids=new Set(data.tasks.map(t=>t.id));
        for(const t of all.tasks)if(!ids.has(t.id)&&matches.some(r=>primary(r)===t.id||r.related_ids?.includes(t.purchase_details?.id)))data.tasks.push(t);
      }
      data.archive=archive.items;
      return data;
    }
    if(method==='POST'&&(board||state.on)==='local'&&payload?.status&&(move||['/tasks/move','/tasks/bulk'].includes(path))){
      const ids=move?[Number(move[1])]:payload.ids;
      const project=state.project,lab=mode==='kanban',status=payload.status;
      const archived=archivedCards(state.board);
      const tasks=ids.map(id=>state.board.tasks.find(t=>t.id===id)||archived.find(t=>t.id===id));
      const special=t=>t&&(lab||status==='archive'||t.archiveEntry||project==='zakupki'&&t.purchase_details?.plan);
      if(tasks.some(special)){
        if(lab&&status==='approved'&&ids.length>1)throw new Error('Одобряйте участие в каждом тендере отдельно.');
        try{
          for(const task of tasks){
            if(!task)throw new Error('Обновите доску и повторите перенос.');
            const entry=task.archiveEntry;
            if(lab){
              const r=entry?records.find(x=>x.id===entry.id):researchMap.byTask.get(task.id);
              if(!r)throw new Error('Обновите карточку тендера.');
              if(studyColumn(r)===status)continue;
              if(status==='approved'&&r.workflow!=='approved'){
                if(r.archived)throw new Error('Сначала верните тендер из архива и проверьте смету.');
                await flow.personal('tender_decide',{...key(r),revision:r.revision,action:'approved'});
                toast('Участие одобрено · подготовка заявки');
              }else{
                await flow.personal('tender_decide',{...key(r),revision:r.revision,action:status==='archive'?'archived':'move',column:status});
              }
              continue;
            }
            if(status==='archive'){
              if(!entry)await flow.personal('archive_task',{task:task.id,title:task.title,project,archived:true});
              continue;
            }
            if(entry&&!canRestore(entry,project))throw new Error('Сначала верните тендер из архива.');
            const c=entry||task.purchase_details;
            if(project==='zakupki'&&c?.plan){
              await flow.personal('order_status',{id:c.plan.tender,related:c.id,revision:c.revision,restore:!!entry,
                status:({todo:'planned',doing:'to_buy',review:'ordered',done:'received'})[status]});
              continue;
            }
            if(entry)await flow.personal('archive_task',{task:task.id,project,archived:false});
            await baseApi('POST','/tasks/'+task.id+'/move',{status,before:null},board);
          }
        }finally{
          await refreshLinks();
          if(lab)await team.refreshNotes();
          if(studyTask)await refreshStudy();
        }
        return;
      }
    }
    if(method!=='POST'||(board||state.on)!=='local'||(!move&&path!=='/tasks/move')||!payload.before)
      return baseApi(method,path,payload,board);
    const tasks=state.board?.tasks||[];
    const project=id=>tasks.find(task=>task.id===id)?.project;
    const target=project(payload.before);
    if(move){
      const before=project(Number(move[1]))===target?payload.before:null;
      return baseApi(method,path,{...payload,before},board);
    }
    const matching=payload.ids.filter(id=>project(id)===target);
    const others=payload.ids.filter(id=>project(id)!==target);
    if(matching.length)await baseApi(method,path,{...payload,ids:matching},board);
    if(others.length)return baseApi(method,path,{...payload,ids:others,before:null},board);
  };
  setProject=(...args)=>{
    team.leave();
    if(mode==='kanban')leave();
    return nativeProject(...args);
  };
  card=(task,all,row)=>{
    if(task.archiveEntry)return archiveCard(task,all,row);
    const item=task.purchase_details,plan=item?.plan;
    if(plan||item?.product)task={...task,title:item.title||task.title,url:purchaseSource(item).offer,
      description:purchaseSummary(item)};
    const node=nativeCard(task,all,row);
    if(task.purchase_stage){
      const stage=el('span',{class:'tag purchase-stage','data-stage':task.purchase_stage},
        el('span',{class:'phase-dot','aria-hidden':true}),task.purchase_details?.plan?orderStates[task.purchase_details.plan.status]:catalog.stageTitle(task.purchase_stage));
      if(row)node.append(stage);
      else{
        node.append(el('div',{class:'research-meta'},stage));
        const facts=purchaseFacts(task.purchase_details||{},!!(plan||item?.product));
        if(facts)node.append(el('small',{class:'feed-sub'},facts));
      }
      const parent=task.purchase_details?.plan?.tender;
      if(parent||item?.product||item?.id?.startsWith('manual-')){
        node.addEventListener('click',e=>{if(!e.target.closest('button,a')){e.stopImmediatePropagation();inspect(item);}},true);
      }
      if(parent){
        const go=flow.act('Тендер № '+parent,()=>linkedTender(parent),'tag url');
        node.append(el('div',{class:'flow-links'},go));
      }
      boardFields.decorate(node,'purchases',task.purchase_details?.id);
    }
    const r=state.on==='local'&&researchMap.byTask.get(task.id);
    if(state.on==='local'&&task.id>0)draggablePurchase(node,r?{...key(r),task:task.id,moveFromResearch:mode==='kanban'&&!r.destination}:{task:task.id,id:task.purchase_details?.id,plan:task.purchase_details?.plan,project:task.project,title:task.title});
    if(!r)return node;
    if(!r.in_research&&!r.destination&&!r.workflow){
      if(!task.purchase_stage&&r.purchase_stage)node.append(el('span',{class:'tag purchase-stage'},catalog.stageTitle(r.purchase_stage)));
      return node;
    }
    const phase=el('span',{class:'tag research-phase','data-phase':r.phase},
      el('span',{class:'phase-dot','aria-hidden':true}),r.workflow&&r.workflow!=='research'?decisions[r.workflow]:studyLabel(r));
    if(row)node.append(phase,returnChip(r));
    else{
      node.append(el('div',{class:'research-meta'},phase,returnChip(r)));
      const links=el('div',{class:'flow-links'},
        flow.act('Закупки · '+r.related_count,()=>showRelated(r),'tag'),
        flow.act('Мои задачи · '+r.open_tasks,()=>showPersonal(r),'tag'));
      if(r.destination)links.append(flow.act((projectList().find(b=>b.slug===r.destination)?.name||r.destination)+' ↗',()=>setProject(r.destination,'local'),'tag url'));
      node.append(links);
      if(mode==='kanban'&&studyColumn(r)==='todo'&&team.stalled(r))
        node.append(flow.act('Проверка не завершена · продолжить',()=>launch(r),'ghost flow-status'));
      if(mode==='kanban'){
        if(r.deadline||r.max_sum)node.append(el('small',{class:'feed-sub'},
          [r.max_sum&&money(r.max_sum),r.deadline&&(at(r.deadline)<Date.now()?'Подача завершена':'До '+local(at(r.deadline),true)+' МСК')].filter(Boolean).join(' · ')));
        const excerpt=researchExcerpt(r);
        if(excerpt)node.append(el('div',{class:'r-summary'},excerpt));
        if(r.estimate)node.append(result(r));
        if(r.risks)node.append(el('div',{class:'r-risk'},r.risks));
        if(r.next_action&&(!excerpt||!r.risks))node.append(el('div',{class:'r-next'},r.next_action));
      }
    }
    const crew=team.people(r,row);
    if(crew)node.append(crew);
    if(mode==='kanban')boardFields.decorate(node,'research',r.id);
    return node;
  };
  async function showRelated(r){
    const fresh=await call('research_get',key(r));
    const box=pane('Закупки · '+(r.number||r.id));
    box.append(relatedPurchases(fresh,{current:()=>here(box),refresh:()=>showRelated(r),report:e=>msg(e.message)}));
  }
  async function showPersonal(r){
    const fresh=await call('research_get',key(r));
    const box=pane('Мои задачи · '+(r.number||r.id));
    flow.connections(box,{...fresh,placements:[],package:null});
  }
  function canRestore(entry,project){
    const r=records.find(r=>r.id===(entry.tender||entry.id));
    return !!entry.manual&&!r?.archived&&(!entry.manual_project||entry.manual_project===project);
  }
  function returnChip(r,archived=false){
    const value=studyReturn(r);
    const hue=roiHue(value?.roi);
    const label=value?(value.preliminary?'≈ ':'')+(value.roi>0?'+':'')+percent(value.roi)+(value.preliminary?' · до накладных':''):
      r.related_count?'Цены '+r.priced_count+'/'+r.related_count:r.estimate?'Цены '+r.estimate.priced+'/'+r.estimate.total:'Нет расчёта';
    const cls='tag roi-chip'+(hue===null?' partial':'');
    const chip=archived?el('span',{class:cls},label):flow.act(label,()=>inspect(r),cls);
    if(hue!==null)chip.style.setProperty('--hue',String(hue));
    chip.title=(value?.preliminary?'Предварительная рентабельность без накладных расходов':'Рентабельность затрат')+' · открыть расчёт';
    return chip;
  }
  function archiveCard(task,all,row){
    const entry=task.archiveEntry;
    const r=records.find(r=>r.id===(entry.tender||entry.id));
    const root=mode==='kanban'&&r;
    const box=nativeCard(task,all,row);
    box.classList.add('flow-archived');
    if(!entry.task){
      box.querySelector('.num')?.remove();
      // A journal can exist before its Kanzo task has been published.
      box.addEventListener('click',event=>{
        event.stopImmediatePropagation();
        inspect(entry);
      },true);
    }
    if(r?.archived)box.append(el('small',{},[archiveLabel(r),r.reason].filter(Boolean).join(' · ')));
    if(root)box.append(returnChip(r,true));
    if(entry.removed)box.append(el('small',{},'Убрано из плана'));
    if(r)box.append(el('small',{},'Тендер № '+(r.number||r.id)));
    if(root||canRestore(entry,state.project)){
      draggablePurchase(box,{id:entry.id,task:entry.task,archive:entry,root:!!root,project:state.project});
    }else box.draggable=false;
    return box;
  }
  function archivedCards(board){
    const rows=mode==='kanban'?records.filter(r=>r.archived).map(r=>({...r,task:primary(r)})):
      (board.archive||[]).filter(x=>x.projects.includes(state.project)&&(state.project!=='zakupki'||x.manual||x.tender||(!records.some(r=>r.id===x.id&&r.workflow)&&['planned','bid','submitted','won','executing','completed','lost'].includes(x.stage))));
    const query=filterQuery();
    return rows.filter(x=>!query||tenderMatch(x,query)||records.some(r=>(x.tender===r.id||x.id===r.id)&&tenderMatch(r,query)))
      .map((x,i)=>({id:x.task||Number.MAX_SAFE_INTEGER-i,status:'archive',title:x.title,archiveEntry:x,project:state.project,tags:[],created_at:'',updated_at:''}));
  }
  let boardError='';
  renderColumns=()=>{
    const board=state.board;
    if(!board||state.on!=='local'||state.project==='$notes'||(mode!=='kanban'&&state.project==='all'))return nativeColumns();
    const lab=mode==='kanban',orders=!lab&&state.project==='zakupki';
    const labels=lab?studyLabels:orders?orderLabels:{archive:'Архив'};
    const statuses=lab||orders?Object.keys(labels):[...board.statuses,'archive'];
    let tasks=board.tasks;
    if(lab){
      tasks=tasks.filter(t=>{
        const r=researchMap.byTask.get(t.id);
        return r&&!r.archived&&primary(r)===t.id&&(r.in_research||r.destination||r.workflow);
      }).map(t=>({...t,status:studyColumn(researchMap.byTask.get(t.id))}));
    }else if(orders){
      tasks=tasks.map(t=>{
        const status=t.purchase_details?.plan?.status;
        return status?{...t,status:({to_buy:'doing',ordered:'review',received:'done'})[status]||'todo'}:t;
      });
    }

    state.board={...board,statuses,tasks:[...tasks,...archivedCards(board)],done_hidden:0,projects:board.projects.length?board.projects:[{slug:'zakupki'}]};
    try{nativeColumns();}finally{state.board=board;}
    boardTitles(labels);
    if(!lab)return;
    const visible=tasks.length;
    $('#header').replaceChildren(el('h1',{},'Исследования'),el('span',{class:'sub'},String(visible)));
    const ids=new Set(board.tasks.map(t=>t.id));
    const missing=filterQuery()?[]:Array.from(new Map(records.filter(r=>r.in_research&&!r.archived&&!ids.has(primary(r)))
      .map(r=>[r.source_key??r.id,r])).values());
    boardNote.replaceChildren();
    if(boardError)boardNote.append(boardError,button('Повторить',()=>reload(true)));
    else if(!previous)boardNote.append('Загружаем исследования…');
    else if(missing.length)boardNote.append('Без задачи Kanzo · '+missing.length,
      button('Показать',()=>unlinked(missing)));
    else if(!visible&&filterQuery())boardNote.append('Нет исследований с этими фильтрами.');
    boardNote.hidden=!boardNote.childNodes.length;
  };

  function unlinked(items){
    const box=pane('Исследования без задачи');
    box.append(el('p',{},'Журналы сохранены. Можно снова связать закупку с задачей Kanzo или создать задачу, если она удалена.'));
    for(const r of items){
      const publish=button('Связать с Kanzo',async()=>{
        publish.disabled=true;
        try{
          await call('kanzo_publish',key(r));
          if(here(box))dialog.close();
          reload(true);
        }catch(e){if(here(box))msg(e.message);publish.disabled=false;}
      });
      box.append(el('h4',{},r.title),actions(button('Журнал',()=>inspect(r)),publish));
    }
  }
  function remember(items){
    records=items;
    researchMap=researchIndex(items);
    researchCount.textContent=String(new Set(records.filter(r=>!r.archived&&(r.in_research||r.workflow||r.destination)).map(r=>r.source_key??r.id)).size);
    taskTools();
  }
  function leave(){
    inspection++;
    if(!mode)return;
    const kanban=mode==='kanban';
    drawer.close();
    mode=null;token++;clearTimeout(timer);root.hidden=true;
    main.classList.remove('show-radar','show-research');
    for(const b of [feedButton,labButton])b.removeAttribute('aria-current');
    if(kanban){
      boardNote.hidden=true;
      state.layout='';
      nativeHash();
      state.allDone=savedDone;
      clearSelection();
      if(state.board)render();
    }
  }
  main.addEventListener('enter-catalog',leave);
  $('#nav').addEventListener('click',e=>{if(e.target.closest('a'))leave();},true);
  $('#new-project-toggle').addEventListener('click',leave);
  window.addEventListener('hashchange',()=>{
    if(/^#all\/(?:\d+\/)?research$/.test(location.hash)){
      if(mode!=='kanban')show('kanban',true);
    }else leave();
  });
  document.addEventListener('keydown',e=>{
    if(!mode||mode==='kanban'||state.task||dialog.open||!$('#search-dialog').hidden||!$('#settings-dialog').hidden||e.target.closest('input,select,textarea')||e.metaKey||e.ctrlKey)return;
    if(e.key==='Escape'){
      if(drawer.id()){e.stopPropagation();drawer.close(true);}else leave();
      return;
    }
    if(['f','n','h'].includes(e.key)){e.preventDefault();e.stopPropagation();if(e.key==='f')search.focus();}
  },true);
  function show(next,keepTask=false){
    team.leave();
    leave();
    if(dialog.open)dialog.close();
    closeSearch();closeMenu();clearSelection();
    if(state.task&&!keepTask)closeTask();
    catalog.leave();mode=next;limit=40;previous='';
    purchasesButton.removeAttribute('aria-current');
    if(mode==='kanban'){
      labButton.setAttribute('aria-current','page');
      main.classList.add('show-research');
      savedDone=state.allDone;
      state.allDone=true;
      boardError='';
      nativeProject('all','local');
      if(state.board)render();
      reload(true);
      return;
    }
    root.hidden=false;main.classList.add('show-radar');
    feedButton.setAttribute('aria-current','page');
    heading.textContent=archived?'Архив тендеров':'Тендеры';
    search.value=lastSearch;
    fallbackFilter.hidden=table.hasPrice();
    resetFilters.hidden=!table.hasFilters();
    container.replaceChildren();count.textContent='';
    problem.hidden=true;
    reload(true);
  }
  function openPurchases(){
    leave();catalog.leave();
    if(dialog.open)dialog.close();
    if(state.task)closeTask();
    setProject('zakupki','local');
  }
  async function reload(force=false){
    clearTimeout(timer);
    if(!mode)return;
    const seq=++token;
    try{
      const [meta,board,progress,chats,placements]=await Promise.all([mode==='feed'?call('feed_status'):null,call('research_board'),
        mode==='feed'?call('registry_progress'):null,brief.overview().catch(()=>null),
        mode==='feed'?call('purchase_groups',{feed:true}):null]);
      if(seq!==token)return;
      team.setChats(chats);
      remember(board.items);
      if(mode==='kanban'){
        const hash=JSON.stringify([Math.floor(Date.now()/60000),records.map(r=>[r.id,r.revision,r.purchase_revision,r.in_research,r.destination,r.column,r.archived,r.links,r.waiting,r.open_tasks,r.related_count,r.priced_count,r.followup_error,r.followup,r.last_event]),chats?.map(c=>[c.thread,c.phase,c.progress,c.helpers,c.research,c.updated_at,c.delegate])]);
        if(force||boardError||hash!==previous){
          boardError='';previous=hash;
          await loadBoard();
        }
        return;
      }
      const newSnapshot=mode==='feed'&&(force||!snapshot.data||snapshot.refreshed!==meta.refreshed||snapshot.attempted!==meta.attempted||snapshot.excluded_count!==meta.excluded_count);
      let fresh=meta;
      if(newSnapshot){
        fresh=await call('feed_read');
        if(seq!==token)return;
        snapshot=fresh;
        data=fresh.data?.rows||[];
        archiveCount.textContent=String(fresh.excluded?.length||0);
      }
      const changed=await table.load([progress.version,fresh.refreshed]);
      if(seq!==token)return;
      refreshing=fresh.refreshing;
      index=feedCardIndex(placements.items,records);
      problem.hidden=mode!=='feed'||!fresh.warning;
      problem.textContent=fresh.warning||'';
      sync.disabled=fresh.refreshing;
      syncLabel.textContent=fresh.refreshing?'Обновление…':'Обновить';
      if(mode==='feed'){
        stamp.hidden=!fresh.refreshed;
        if(fresh.refreshed){
          const time=fresh.refreshed*1000;
          stamp.textContent=feedStamp(fresh.refreshed);
          stamp.dateTime=new Date(time).toISOString();
        }
        sync.setAttribute('aria-label',syncLabel.textContent+
          (fresh.refreshed?' · Последнее обновление '+local(fresh.refreshed*1000,true)+' МСК':''));
        drawer.poll();
      }
      const hash=JSON.stringify([fresh.refreshed,fresh.revision,Math.floor(Date.now()/60000),placements.items,records.map(r=>[r.id,r.revision,r.purchase_revision,r.in_research,r.destination,r.links.length,team.activity(r)])]);
      if(purchaseDragging()||table.isDragging()){
        if(changed||newSnapshot)previous='';
        return;
      }
      if(force||changed||hash!==previous||newSnapshot){
        if(previous&&hash!==previous&&records.length&&!state.task)loadBoard();
        draw();previous=hash;
      }
    }catch(e){
      if(seq===token&&mode==='kanban'){
        boardError=e.message;
        if(state.board)renderColumns();
      }else if(seq===token){problem.hidden=false;problem.textContent=e.message;sync.disabled=false;}
    }finally{
      if(seq===token&&mode)timer=setTimeout(()=>{if(!document.hidden)reload();},mode==='kanban'?3500:refreshing?1700:8000);
    }
  }
  document.addEventListener('visibilitychange',()=>{if(mode&&!document.hidden)reload(true);});
  function refreshCrew(){
    if(mode)reload();
  }
  window.addEventListener('focus',refreshCrew);
  window.addEventListener('zakaz-agent-finished',refreshCrew);
  search.oninput=()=>{lastSearch=search.value;refilter();};
  function refilter({keepPosition=false}={}){
    if(!keepPosition){limit=40;container.scrollTop=0;}
    draw();
  }
  function draw(){
    const words=search.value.trim().toLowerCase().replaceAll('ё','е').split(/\s+/);
    const match=r=>{
      const haystack=[r.title,r.customer,r.id,r.number,r.risks,r.note].join(' ').toLowerCase().replaceAll('ё','е');
      return words.every(w=>haystack.includes(w));
    };
    if(mode!=='feed')return;
    const now=Date.now();
    const source=archived?(snapshot.excluded||[]).map(row=>({...row,excluded:true})):data.filter(row=>at(row.deadline)>now);
    const list=table.filterRows(source.filter(match));
    count.textContent=list.length.toLocaleString('ru-RU');
    const scroll=container.scrollTop,left=container.scrollLeft;
    const focus=document.activeElement?.closest('.feed-sort')?.closest('th')?.dataset.column;
    const focusResearch=container.contains(document.activeElement)&&document.activeElement?.dataset.researchId;
    container.replaceChildren();
    fallbackFilter.hidden=Boolean(snapshot.data)&&table.hasPrice();
    table.markFilter(fallbackFilter,'max_sum');
    resetFilters.hidden=!table.hasFilters();
    if(archived||snapshot.data)table.render(list,limit,now);
    if(!list.length){
      if(archived||snapshot.data)container.append(el('p',{class:'radar-empty'},source.length?'Нет тендеров по этим условиям':archived?'Архив пуст':'Открытых закупок нет'));
    }
    if(focus)[...container.querySelectorAll('th[data-column]')].find(th=>th.dataset.column===focus)
      ?.querySelector('.feed-sort')?.focus({preventScroll:true});
    if(focusResearch)container.querySelector(`[data-research-id="${CSS.escape(focusResearch)}"]`)?.focus({preventScroll:true});
    if(limit<list.length)container.append(button('Показать ещё '+Math.min(list.length-limit,40),()=>{limit+=40;draw();},'btn radar-more'));
    container.scrollTo(left,scroll);
  }
  const saving=new Set();
  async function saveToBoard(r,destination){
    if(saving.has(r.id))return;
    saving.add(r.id);
    const box=pane('Сохранение закупки');
    box.append(el('p',{},r.title));
    try{
      await dropPurchase(r,destination);
      if(here(box))dialog.close();
    }catch(e){if(here(box))msg(e.message);}
    finally{saving.delete(r.id);}
  }
  function launch(r){
    if(r.archived)return toast('Тендер в архиве');
    const request=researchBrief(r);
    if(r.workflow&&r.workflow!=='research'){
      request.research=false;
      request.draft=r.workflow==='approved'?'Подготовь пакет заявки и распредели тендер по подходящим доскам.':'Сверь текущее состояние и предложи следующий шаг.';
      request.plan='Прочитай research_get для ID '+JSON.stringify(r.id)+'. Работай по текущему этапу. Не отправляй заявку и не заказывай материалы.';
    }
    brief({...request,record:r,back:()=>inspect(r)});
  }
  function assign(task){
    const r=state.on==='local'&&researchMap.byTask.get(task);
    return r?launch(r):brief({task});
  }

  function profitFormula(revenue,cost,profit){
    return cents(revenue)+' − '+cents(cost)+' = '+cents(profit);
  }
  function result(r,showFormula=false){
    const f=r.forecast,e=r.estimate;
    if(!e)return null;
    const t=el('div',{class:'radar-math'});
    if(f?.profit_kopecks!=null){
      t.append(el('strong',{class:f.profit_kopecks>=0?'forecast':'urgent'},cents(f.profit_kopecks)+' · '+percent(f.roi)),
        el('small',{},'Прогноз прибыли · Рентабельность затрат'));
      if(showFormula)t.append(el('small',{},'Маржинальность '+percent(f.profit_kopecks*100/e.bid_kopecks)),el('small',{},'Оферта − затраты'),el('small',{},profitFormula(e.bid_kopecks,e.cost_kopecks,f.profit_kopecks)));
    }else{
      t.append(el('strong',{},'Учтённые затраты '+cents(e.cost_kopecks)),
        el('small',{},'Цены '+e.priced+' из '+e.total+(!e.overhead_included?' · Накладные расходы ещё не учтены':'')));
    }
    return t;
  }
  function projects(title,selected,items=projectList()){
    const choices=items.filter(p=>p.slug!=='zakupki').map(p=>[p.slug,p.name]);
    if(selected&&!choices.some(([k])=>k===selected))choices.push([selected,selected+' · проект недоступен']);
    return select(title,[['',title],...choices],selected);
  }
  function chooseDestination(r){
    const boardList=projectList().filter(board=>board.slug!=='zakupki');
    if(!boardList.length){pane('Сохранить на доску').append(el('p',{},'Создайте тематическую доску в боковом меню.'));return;}
    const choices=[['','Выберите доску'],...boardList.map(board=>[board.slug,board.name])];
    const target=select('Доска',choices);
    const save=button('Сохранить',()=>{
      if(!target.value)return;
      const name=choices.find(([slug])=>slug===target.value)[1];
      saveToBoard({...r,from_feed:true},{project:target.value,name});
    },'btn primary');
    save.disabled=true;
    target.onchange=()=>{save.disabled=!target.value;};
    pane('Сохранить на доску').append(el('p',{},r.title),actions(target,save));
    target.focus();
  }
  function purchaseFacts(item,skipPrice=false){
    return [!skipPrice&&item.price_kopecks!=null?'Цена '+cents(item.price_kopecks):'',
      item.delivery_date?'Доставка '+item.delivery_date.split('-').reverse().join('.'):'',
      item.result?.cost_kopecks!=null?'Фактические затраты '+cents(item.result.cost_kopecks):''].filter(Boolean).join(' · ');
  }
  function relatedPurchases(r,view){
    const related=r.related_purchases||[];
    const add=async purchase=>{
      const form=body.firstElementChild;
      await call('research_link',{...key(r),related:purchase.id,linked:true});
      if(view.inline&&dialog.open&&body.firstElementChild===form)dialog.close();
      if(view.current())await view.refresh();
    };
    const create=()=>catalog.edit(null,{standalone:true,onSaved:add});
    const section=el('section',{class:'purchase-placements'});
    if(!view.inline)section.append(el('h4',{},'Связанные закупки'));
    const remove=item=>{
      const control=button('',async()=>{
        if(control.disabled)return;
        control.disabled=true;
        try{
          await call('research_link',{...key(r),related:item.id,linked:false});
          if(view.current())await view.refresh();
        }catch(e){if(view.current())view.report(e);}
        finally{control.disabled=false;}
      },'ghost plan-remove');
      control.append(icon('close'));
      control.setAttribute('aria-label','Убрать связь с закупкой «'+item.title+'»');
      return control;
    };
    section.append(tenderPlan(related,{inspect,remove:r.archived?null:remove,link,
      stageTitle:catalog.stageTitle,missing:view.inline&&onlyMissing,
      onFilter:value=>{if(view.inline){onlyMissing=value;tabs.purchases.scrollTop=0;}}}));
    if(!r.archived&&(!r.workflow||['research','won','executing'].includes(r.workflow)))section.append(actions(flow.act('Добавить позицию',()=>flow.editLine(r)),button('Привязать закупку',()=>catalog.choosePurchase({title:'Привязать закупку',
      onSelect:add,onCreate:create,onPurchasesBoard:true,exclude:[r.id,...related.map(item=>item.id)]}))));
    return section;
  }
  function purchasePlacements(item,group,view){
    const task=group.links.find(l=>l.project==='zakupki')?.task;
    const boards=projectList().filter(p=>p.slug!=='zakupki');
    const linked=new Set(group.links.map(l=>l.project));
    const links=el('div',{class:'purchase-placements'});
    for(const board of boards.filter(p=>linked.has(p.slug))){
      const go=button(board.name+' ↗',async()=>{
        dialog.close();leave();setProject(board.slug,'local');await openTask(task);
      });
      const remove=button('Убрать',async()=>{
        remove.disabled=true;
        try{
          await call('purchase_board_remove',{task,project:board.slug});
          await refreshLinks();
          if(view.current())await view.refresh();
        }catch(e){if(view.current())view.report(e);}
        finally{remove.disabled=false;}
      });
      remove.setAttribute('aria-label','Убрать с доски «'+board.name+'»');
      links.append(actions(go,remove));
    }
    const available=boards.filter(p=>!linked.has(p.slug)&&!group.archived_projects?.includes(p.slug));
    if(!boards.length)return null;
    const project=projects('Выберите доску',null,available);
    const move=group.in_research===1;
    const add=button(move?'Перенести на доску':'Добавить на доску',async()=>{
      if(!project.value)return;
      project.disabled=add.disabled=true;
      try{
        const destination=project.value;
        await call('project_link',{...key(item),project:destination,move_from_research:move});
        if(move&&view.current()){
          if(dialog.open)dialog.close();
          leave();setProject(destination,'local');
          await refreshLinks();
          if(state.project===destination)await openTask(task);
          return;
        }
        await refreshLinks();
        if(view.current())await view.refresh();
      }catch(e){if(view.current())view.report(e);}
      finally{project.disabled=add.disabled=false;}
    });
    add.hidden=true;
    project.onchange=()=>{add.hidden=!project.value;};
    if(available.length)links.append(actions(project,add));
    return links;
  }
  function chain(r){
    const status=el('span',{class:r.followup_error?'urgent':''},currentStep(r));
    const list=el('details',{class:'flow-chain'},el('summary',{},'Цепочка действий',status));
    const tasks=new Map(r.personal_tasks.map(t=>[t.note,taskHeadline(t)]));
    for(const entry of studyTimeline(r)){
      const time=globalThis.ZakazLocale.fullTime(entry.recorded_at);
      if(entry.kind){
        let detail=tasks.get(entry.note)||entry.detail;
        if(entry.kind==='move')detail=studyLabels[detail]||detail;
        if(entry.kind==='transfer')detail=projectList().find(p=>p.slug===detail)?.name||detail;
        const title=stepLabels[entry.kind]||orderStates[entry.kind.replace(/^order_/,'')]||'Изменение';
        const event=el('div',{class:'history-entry'},el('small',{},title+' · '+time));
        if(detail)event.append(tasks.has(entry.note)?button(briefLine(detail),()=>team.openPersonal(entry.note),'team-link'):journalNote(detail));
        list.append(event);
        continue;
      }
      const event=el('details',{class:'history-entry study-event'},
        el('summary',{},el('small',{},[entry.comment?'Комментарий':phases[entry.phase],historyAuthor(entry.actor),time].join(' · ')),
          briefLine(entry.note,110)),journalNote(entry.note));
      event.dataset.version=entry.revision||entry.recorded_at;
      if(entry.estimate)event.append(el('small',{},'Цены '+entry.estimate.priced+' из '+entry.estimate.total+' · расходы '+cents(entry.estimate.cost_kopecks)));
      list.append(event);
    }
    return list;
  }
  function contributors(r){
    return contributionList(r,brief.portrait,brief.openTaskChat&&
      (thread=>linkedTender(r.id,'chat',thread).catch(e=>toast(e.message||String(e)))));
  }
  function renderStudy(box,r,view,group){
    if(!view.inline)box.append(chain(r),contributors(r));
    const placements=group&&!r.archived&&purchasePlacements(group.purchase,group,view);
    const controls=view.controls||el('div',{class:'props study-controls'});
    controls.replaceChildren();
    controls.append('Тендер',el('span',{},r.archived?archiveLabel(r):studyLabel(r)));
    if(placements&&!r.archived)controls.append('Доска',placements);
    if(!r.archived)box.append(el('div',{class:'flow-controls'},flow.controls(r)));
    else if(!view.inline)box.prepend(flow.act('Вернуть из архива',()=>flow.transition(r,'restore'),'btn primary task-primary'));
    if(r.reason)box.append(el('p',{},r.reason));
    if(!view.controls)box.append(controls);
    if(r.stage_change)box.append(el('small',{class:'study-change'},purchaseChange(r.stage_change,catalog.stageTitle)));
    if(!view.inline&&r.max_sum)box.append(el('p',{},'Начальная цена '+money(r.max_sum)+(r.deadline?' · до '+local(at(r.deadline),true)+' МСК':'')));
    if(r.estimate)box.append(el('details',{class:'study-breakdown',open:!view.inline},el('summary',{},'Как посчитано'),result(r,true),
      el('p',{},'Оферта '+cents(r.estimate.bid_kopecks)+' · Расходы '+cents(r.estimate.cost_kopecks)+' · Позиций '+r.estimate.priced+' из '+r.estimate.total)));
    if(view.inline){
      tabs.purchases.replaceChildren(relatedPurchases(r,view));
      tabs.notes.replaceChildren(tenderTasks(r,team.openPersonal,flow.addTask));
      tabs.countTasks(r.personal_tasks.filter(t=>!t.archived&&!['cancelled','done'].includes(t.state)).length);
    }else{
      if(r.risks)box.append(el('h4',{class:'urgent'},'Риски'),journalNote(r.risks));
      if(r.next_action&&!r.archived)box.append(el('h4',{},'Следующий шаг'),journalNote(r.next_action));
      box.append(relatedPurchases(r,view));
    }
    flow.connections(box,r,!view.inline);
    if(!view.inline)boardFields.editor(box,'research',r.id);
  }
  async function linkedTender(id,tab='card',thread){
    const {items}=await call('research_board');
    const record=items.find(r=>r.id===id);
    if(!record)throw new Error('Не удалось найти связанный тендер');
    const task=primary(record)||record.links?.find(l=>l.task)?.task||record.task;
    remember(items);
    if(!task)return inspect(record);
    if(state.task===task&&taskPanel.classList.contains('shown')){
      if(dialog.open)dialog.close();
    }else await showResearchCard(record,task);
    if(state.task!==task)return;
    if(tab==='purchases')tabs.showPurchases();
    else if(tab==='chat'){
      const chats=await brief.overview();
      const chat=thread?chats.find(c=>c.thread===thread&&record.links.some(l=>l.task===c.task)):researchCrew(record,chats)[0];
      if(state.task!==task)return;
      if(!chat)throw new Error('Для этого тендера пока нет чата');
      await brief.openTaskChat(task,chat);
    }else tabs.card();
  }
  function tenderShortcut(r){
    const button=flow.act('Тендер № '+(r.number||r.id),()=>linkedTender(r.id),'item-parent');
    button.title=r.title;
    button.append(el('span',{'aria-hidden':'true'},' →'));
    return button;
  }
  function openStudyCard(task){
    if(dialog.open)dialog.close();
    return openTask(task);
  }
  let inspection=0;
  async function inspect(input){
    const request=++inspection;
    const known=records.find(r=>r.id===input.id);
    const linked=known&&primary(known);
    if(linked)return openStudyCard(linked);
    const previous=dialog.open?body.firstElementChild:null;
    const previousTask=state.task;
    let box;
    try{
      const [groups,board,chats]=await Promise.all([call('purchase_groups',key(input)),call('research_board'),brief.overview()]);
      if(request!==inspection||state.task!==previousTask||previous&&!here(previous))return;
      const group=groups.items[0];
      if(!group)throw new Error('Закупка не найдена');
      const item=group.purchase;
      const task=group.links.find(l=>l.project==='zakupki')?.task;
      const record=board.items.find(r=>r.id===item.id);
      if(record&&task){
        remember(board.items);
        return openStudyCard(task);
      }
      box=pane(record?'Тендер':'Закупка');
      const view={current:()=>here(box),refresh:()=>inspect(item),report:e=>msg(e.message)};
      team.setChats(chats);

      if(item.plan){
        const r=await call('research_get',{id:item.plan.tender});
        if(!here(box))return;
        const c=r.related_purchases.find(c=>c.id===item.id)||item;
        box.append(tenderShortcut(r),purchaseDetail(c,link));
        if(c.decision)box.append(el('h4',{},'Примечание'),el('p',{class:'item-notes'},c.decision));
        if(c.plan.alternatives)box.append(el('h4',{},'Альтернативы'),el('p',{class:'item-notes'},c.plan.alternatives));
        const controls=flow.lineActions(r,c)||actions();
        controls.append(button('Документы',()=>catalog.files({...item,task})));
        box.append(controls);
        return;
      }
      if(!record){
        for(const parent of board.items.filter(r=>r.related_ids?.includes(item.id)))box.append(tenderShortcut(parent));
      }
      if(!record&&(item.product||item.id.startsWith('manual-')||item.stage==='planned')){
        box.append(purchaseDetail(item,link));
      }else{
        box.append(el('h3',{},item.title),actions(link('Источник ↗',item.url)));
        const facts=purchaseFacts(item);
        if(facts)box.append(el('p',{},facts));
      }
      if(item.decision&&!group.in_research)box.append(el('p',{},item.decision));
      if(item.result?.summary){
        box.append(el('p',{},item.result.summary));
        const {revenue_kopecks:revenue,cost_kopecks:cost}=item.result;
        if(revenue!=null&&cost!=null){
          box.append(el('div',{class:'radar-math'},el('strong',{},'Фактическая прибыль'),
            el('small',{},'Выручка − затраты'),el('small',{},profitFormula(revenue,cost,revenue-cost))));
        }
        const evidence=link('Акт или отчёт ↗',item.result.evidence_url);
        if(evidence)box.append(evidence);
      }
      const target={...item,task,isTender:!!record};
      const details=actions(!record?button('Изменить закупку',()=>catalog.edit(target)):null,
        button('Договоры и документы',()=>catalog.files(target)),
        task?button('Обсуждение задачи',async()=>{dialog.close();await openTask(task);}):null);
      if(!record){
        const start=button('Начать исследование',async()=>{
          start.disabled=true;
          try{
            const saved=await call('research_enqueue',key(item));
            if(saved.kanzo_warning)toast(saved.kanzo_warning);
            else if(saved.created){
              try{
                const run=await brief.startResearch(saved);
                toast(run.warning||'Проверку начал агент «'+run.agent+'»');
              }catch(e){toast('Тендер в очереди. '+e.message);}
            }
            await refreshLinks();
            if(here(box))await inspect(saved);
          }catch(e){if(here(box))msg(e.message);}
          finally{start.disabled=false;}
        },'btn primary');
        box.append(actions(start),details);
        const placements=purchasePlacements(item,group,view);
        if(placements)box.append(el('div',{class:'props study-controls'},'Доска',placements));
        boardFields.editor(box,'purchases',item.id);
        return;
      }
      const r=await call('research_get',key(item));
      if(!here(box))return;
      const toolbar=actions(button(r.phase==='queued'?'Поручить агенту':'Продолжить с агентом',()=>launch(r),'btn primary'),
        brief.chats&&task?button('Чаты исследования',()=>brief.chats(task)):null);
      if(r.customer)box.append(el('p',{},r.customer));
      if(!r.archived)box.prepend(button('Изменить тендер',()=>catalog.edit(target),'btn primary task-primary'));
      box.append(toolbar,details,team.discussion(r));
      renderStudy(box,r,view,group);
    }catch(e){
      if(request!==inspection)return;
      if(box&&here(box))msg(e.message);
      else if(!box&&(!previous||here(previous)))toast(e.message);
    }
  }
  const taskPanel=$('#panel');
  const studySummary=el('section',{class:'study-summary','aria-label':'Состояние исследования',hidden:true});
  const studyChain=el('div',{class:'study-chain'});
  $('#p-title').after(studySummary,studyChain);
  const studyControls=el('div',{class:'study-controls'});
  const statusControl=$('#p-status').parentElement;
  const nativeLabel=statusControl.previousSibling;
  if(nativeLabel?.nodeType===3){
    const statusLabel=el('span',{class:'native-status-label'},nativeLabel.textContent);
    nativeLabel.replaceWith(statusLabel);
  }
  statusControl.after(studyControls);
  const studyContent=el('div',{class:'radar-detail'});
  const studyDetails=el('section',{class:'section research-drawer-details',hidden:true},studyContent);
  const taskDocuments=$('#task-documents');
  // Keep Kanzo's original controls mounted so editing, tags and keyboard
  // navigation keep working when the tender properties are folded.
  const props=statusControl.closest('.props');
  const description=$('#p-desc').closest('.section');
  // The standard Kanzo renderer misses bare URLs after a line break.
  const nativeShowDesc=showDesc;
  showDesc=()=>{
    nativeShowDesc();
    const view=$('#p-desc-view'),text=$('#p-desc').value;
    if(!view.hidden&&/https?:\/\//i.test(text))view.innerHTML=markdown(chatMarkdown(text));
  };
  const factsList=el('dl',{class:'study-record'});
  const options=el('details',{class:'study-options',hidden:true},el('summary',{},'Свойства и описание'),factsList);
  options.ontoggle=()=>{if(options.open)fit($('#p-desc'));};
  const url=$('#p-url');
  const visit=el('a',{class:'study-visit',target:'_blank',rel:'noopener noreferrer'},'Открыть ↗');
  url.after(visit);
  function refreshUrl(){
    const target=url.value.trim();
    visit.hidden=!/^https?:\/\//i.test(target)||!url.validity.valid;
    if(visit.hidden)visit.removeAttribute('href');else visit.href=target;
  }
  url.addEventListener('input',refreshUrl);
  const summaryBody=el('div',{class:'study-brief'});
  studySummary.after(summaryBody,studyDetails,studyChain,options);
  let onlyMissing=false;
  let studyTask,studyRevision,studyPurchaseRevision,studyEvents,studyRequest=0;
  const eventKey=r=>JSON.stringify([r.last_event,r.followup,r.followup_error,r.waiting,r.column,r.archived,r.destination,r.open_tasks]);
  async function refreshStudy(){
    const task=studyTask;
    const record=researchMap.byTask.get(task);
    if(!record)return;
    const request=++studyRequest;
    studyRevision=record.revision;studyPurchaseRevision=record.purchase_revision;studyEvents=eventKey(record);
    const current=()=>state.task===task&&taskPanel.classList.contains('shown')&&
      request===studyRequest;
    try{
      const [research,groups]=await Promise.all([call('research_get',key(record)),call('purchase_groups',key(record))]);
      if(!current())return;
      studyRevision=research.revision;
      const group=groups.items[0];
      const view={inline:true,controls:studyControls,current,refresh:refreshStudy,report:e=>toast(e.message)};
      const expanded=new Set([...studyChain.querySelectorAll('.study-event[open]')].map(n=>n.dataset.version));
      const history=chain(research);
      for(const event of history.querySelectorAll('.study-event'))event.open=expanded.has(event.dataset.version);
      renderTenderBrief(summaryBody,research,tabs,link);
      history.open=!!studyChain.firstElementChild?.open;
      const people=contributors(research);
      studyChain.replaceChildren(history,people);
      studyContent.replaceChildren();
      renderStudy(studyContent,research,view,group);
    }catch(e){
      if(!current())return;
      studyChain.replaceChildren();
      studyControls.replaceChildren();
      for(const pane of [studyContent,tabs.purchases,tabs.notes]){
        pane.replaceChildren(el('p',{role:'status'},e.message),button('Повторить',refreshStudy));
      }
    }
  }
  const research=button('Закупка',async()=>{
    const id=state.task;
    const current=researchMap.byTask.get(id);
    if(current)return openStudyCard(id);
    try{
      const {card}=await call('task_context',{task:id});
      if(card&&state.task===id)await inspect(card);
    }catch(e){toast(e.message);}
  });
  const edit=$('#edit-purchase');
  const chats=button('Чаты задачи',()=>brief.chats(state.task));
  research.classList.add('drawer-modal-link');
  chats.classList.add('drawer-modal-link');
  edit.after(research,chats);
  function manualArchive(task,project){
    return state.board?.archive?.find(a=>a.task===task&&a.projects.includes(project)&&canRestore(a,project));
  }
  const taskAction=flow.act('',async()=>{
    const task=state.task,project=state.project;
    const record=researchMap.byTask.get(task);
    if(record?.archived)await flow.transition(record,'restore');
    else if(manualArchive(task,project)){
      await flow.personal('archive_task',{task,project,archived:false});
      await loadBoard();
      await refreshLinks();
    }else if(record){
      const group=(await call('purchase_groups',key(record))).items[0];
      if(state.task!==task||project!==state.project)return;
      if(!group||group.archived)throw new Error('Обновите карточку тендера.');
      return catalog.edit({...group.purchase,task,isTender:true});
    }else return;
    if(state.task!==task||project!==state.project)return;
    closeTask();
    const target=document.querySelector('.column:not([data-status="archive"]) .card[data-id="'+task+'"]');
    target?.scrollIntoView({block:'nearest',inline:'nearest'});
  },'btn primary task-primary');
  taskAction.hidden=true;
  $('#p-wide').before(taskAction);
  function taskTools(){
    const r=researchMap.byTask.get(state.task);
    const current=state.on==='local'&&taskPanel.classList.contains('shown')&&state.task;
    const restore=current&&(r?.archived||manualArchive(current,state.project));
    taskAction.hidden=!(current&&(restore||r));
    taskAction.textContent=restore?'Вернуть из архива':'Изменить тендер';
    $('#invoke-agent').hidden=!!r?.archived;
    team.commentHint(r?.archived?null:r);
    const next=current&&r?current:null;
    const facts=next?[r.number&&'Тендер № '+r.number,r.customer,r.max_sum&&money(r.max_sum),
      r.deadline&&'до '+local(at(r.deadline),true)+' МСК'].filter(Boolean).join(' · '):'';
    const stage=r?.purchase_stage&&catalog.stageTitle(r.purchase_stage);
    renderResearchSummary(studySummary,next?r:null,r?studyLabel(r):'',next?team.activity(r):'',facts,r?.archived?archiveLabel(r):r?.workflow?decisions[r.workflow]:stage);
    refreshUrl();
    if(next)factsList.replaceChildren(...researchFacts(r).flatMap(([label,text])=>[el('dt',{},label),el('dd',{},text)]));
    if(studyTask!==next){
      studyTask=next;studyRevision=null;studyRequest++;
      onlyMissing=false;options.open=false;options.hidden=!next;
      summaryBody.replaceChildren();summaryBody.hidden=!next;
      const docs=next?tenderDocuments(r,{call,link,button}):null;
      tabs.study(!!next,docs?.load);
      if(next){
        options.append(props,description);
        tabs.countTasks(r.open_tasks||0);
        tabs.notes.append(el('p',{class:'team-sub'},'Загружаем задачи…'));
        tabs.files.replaceChildren(docs.node,taskDocuments);
      }else{
        options.after(props,description,taskDocuments);
        tabs.files.replaceChildren();
      }
      studyControls.replaceChildren();
      studyChain.replaceChildren();
      studyDetails.hidden=!next;
      studyContent.replaceChildren();
      studyDetails.replaceChildren(studyContent);
      if(next){
        const fields=el('div',{class:'radar-detail'});
        studyContent.append(el('p',{role:'status'},'Загрузка…'));
        studyDetails.append(fields);
        boardFields.editor(fields,'research',r.id);
      }
    }
    if(next&&(studyRevision==null||r.revision>studyRevision||studyPurchaseRevision!==r.purchase_revision||studyEvents!==eventKey(r)))refreshStudy();
    research.hidden=!!r||edit.hidden||state.on!=='local';
    research.textContent='Открыть закупку';
    chats.hidden=!!r||!brief.chats||!state.task||state.on!=='local';
  }
  async function refreshLinks(){
    if(mode)return reload(true);
    const seq=++token;
    const board=await call('research_board');
    if(seq!==token)return;
    remember(board.items);
    if(state.board)renderColumns();
  }
  const team=installTeam({call,brief,catalog,dialog,body,open,msg,boardFields,leaveBoard:leave,inspect,openTender:linkedTender,
    refresh:()=>refreshLinks().catch(e=>toast(e.message)),phases});
  const tabs=brief.installTaskChat(taskPanel,task=>researchMap.byTask.get(task));
  catalog.setTenderSearch(async(query,kind)=>{
    const matches=records.filter(r=>tenderMatch(r,query));
    const rows=[];
    for(const record of matches){
      const root=record.id;
      const add=(icon,title,detail,status,open,data={})=>rows.push({root,icon,title,detail,status,open,...data});
      if(kind==='all')add('search',record.title,'Исследования',studyLabel(record),()=>inspect(record),{task:primary(record)});
      // A broad search shows the matching tenders. Expand a narrow match in place.
      if(matches.length>8&&kind==='all'&&![record.number,record.id,record.source_key?.split('estore:')[1]].includes(query.replace(/^№\s*/,'')))continue;
      const r=await call('research_get',{id:root});
      for(const t of r.personal_tasks)add('human',t.text,'Мои задачи',t.archived?'Архив':personalStates[t.original_state],()=>team.openPersonal(t.note));
      if(kind!=='all')continue;
      for(const c of r.related_purchases)add('catalog-purchases',c.title,'Закупки',c.archived?'Архив':orderStates[c.plan?.status]||catalog.stageTitle(c.stage),()=>inspect(c),{purchase:c.id,task:c.task});
      for(const b of r.placements)add('board',projectList().find(p=>p.slug===b.project)?.name||b.project,'Доска · '+r.title,placementStatus(b),()=>inspect(r),{task:b.task});
    }
    return rows;
  });
  catalog.setPurchaseOpener(inspect);
  catalog.setPurchaseSaved(async(saved,task)=>{
    const current=researchMap.byTask.get(state.task);
    if(!current&&mode!=='feed')return;
    const editing=state.task===task&&current?.id===saved.id;
    await refreshLinks();
    if(editing&&state.task===task&&mode==='kanban'&&!researchMap.byTask.has(task))closeTask();
  });
  catalog.setPurchasesBoardOpener(openPurchases);
  installProcurementSettings({call,button,reload});
  // Kanzo rebuilds the sidebar on refresh. Keep built-in views next to the
  // project rows and reuse the original create button and its handlers.
  const nav=$('#nav');
  nav.setAttribute('aria-label','Доски');
  async function dropPurchase(source,destination){
    const original=records.find(r=>source.from_feed?r.source_key==='estore:'+source.id:r.id===source.id);
    if(source.excluded||source.root){
      if(original)await flow.personal('tender_decide',{id:original.id,revision:original.revision,action:'restore'});
      else await call('feed_exclude',{id:source.id,excluded:false});
      await refreshLinks();
      if(destination.research&&original)return toast('Тендер возвращён из архива');
    }else if(source.archive){
      await flow.personal('archive_task',{task:source.task,project:source.project,archived:false});
      await loadBoard();
    }
    if(!source.id&&source.task){
      const {card}=await call('task_context',{task:source.task});
      if(!card&&destination.project){
        await baseApi('PATCH','/tasks/'+source.task,{project:destination.project},'local');
        await loadBoard();
        return toast('Карточка перенесена на доску «'+destination.name+'»');
      }
      if(card)source={...source,id:card.id,plan:card.plan};
    }
    if(destination.notes||destination.orders){
      let id=source.id;
      if(source.from_feed)id=(await call('feed_save',{id})).id;
      const tender=records.find(r=>r.id===id);
      if(destination.notes){
        if(tender)return flow.addTask(tender);
        return team.newLinkedNote(id,source.title);
      }
      if(tender)return flow.editLine(tender);
      if(!id)return catalog.edit(null,{standalone:true});
      const item=(await call('purchase_groups',{id})).items[0]?.purchase;
      if(item?.stage==='planned')return openPurchases();
      if(source.from_feed||item?.stage==='review'){
        const r=await call('research_enqueue',{id});
        await refreshLinks();
        return flow.editLine(r);
      }
      return inspect({id});
    }
    if(destination.research&&source.plan?.tender)return inspect({id:source.plan.tender});
    if(destination.project&&source.task&&state.board?.archive?.some(a=>a.task===source.task&&a.manual&&a.projects.includes(destination.project))){
      await flow.personal('archive_task',{task:source.task,project:destination.project,archived:false});
    }
    const result=await placePurchase(call,source,destination);
    let message=result.kanzo_warning||'Карточка на доске «'+destination.name+'»';
    if(destination.research&&result.created&&!result.kanzo_warning){
      try{
        const launch=await brief.startResearch(result);
        message=launch.warning||'Проверку начал агент «'+launch.agent+'»';
      }catch(e){message='Тендер в очереди. '+(e.message||String(e));}
    }
    await refreshLinks();
    await loadBoard();
    toast(message);
  }
  const purchaseDragging=installPurchaseDrop(nav,labButton,state,(source,destination)=>{
    dropPurchase(source,destination)
      .catch(error=>toast(error.message));
  },{orders:purchasesButton,notes:team.notesButton});
  const createBoard=$('#new-project-toggle');
  createBoard.setAttribute('aria-label',tr('New project'));
  createBoard.replaceChildren(createBoard.firstElementChild);
  const headingRow=el('div',{class:'boards-heading'},
    el('span',{class:'boards-label'},tr('Projects')),createBoard);
  const nativeNav=renderNav;
  renderNav=()=>{
    if(purchaseDragging()||state.dragging)return;
    const focused=document.activeElement;
    nativeNav();
    const all=nav.querySelector(':scope > a[href="#all"]');
    if(!all)return;
    const label=all.nextElementSibling;
    if(label?.matches('.label:not(.board-label)'))label.remove();
    nav.querySelector('.item[data-slug="zakupki"]')?.remove();
    const purchases=projectList().find(p=>p.slug==='zakupki');
    purchasesCount.textContent=purchases?.open||'';
    const active=state.on==='local'&&state.project==='zakupki'&&!mode&&!main.matches('.team-active,.notes-active');
    if(active)purchasesButton.setAttribute('aria-current','page');else purchasesButton.removeAttribute('aria-current');
    all.replaceWith(headingRow,team.notesButton,labButton,purchasesButton);
    if([createBoard,team.notesButton,labButton,purchasesButton].includes(focused)){
      focused.focus({preventScroll:true});
    }
  };
  const addPurchase=button('Закупка',()=>catalog.edit(null,{standalone:true}),'btn primary create-entry');
  addPurchase.prepend(icon('plus'));
  addPurchase.hidden=true;
  $('#new-task').after(addPurchase);
  const previousHeader=renderHeader;
  renderHeader=()=>{
    previousHeader();
    addPurchase.hidden=mode==='kanban'||state.on!=='local'||state.project!=='zakupki'||main.classList.contains('notes-active');
    const heading=$('#header h1');
    if(!addPurchase.hidden&&heading)heading.textContent='Закупки';
  };
  if(state.board)renderNav();
  taskTools();
  const taskObserver=new MutationObserver(taskTools);
  taskObserver.observe(edit,{attributes:true,attributeFilter:['hidden']});
  taskObserver.observe(taskPanel,{attributes:true,attributeFilter:['aria-hidden']});
  taskObserver.observe($('#p-key'),{childList:true});
  if(new URLSearchParams(location.search).get('section')==='tenders')show('feed');
  else if(globalThis.ZakazOpenResearch)show('kanban',true);
  else if(globalThis.ZakazOpenFeed ?? initial)show('kanban');
  else refreshLinks().catch(e=>toast(e.message));
  return {leave,show,assign};
}
