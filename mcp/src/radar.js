// Active registry rows are disposable. Only an explicit save or research request
// promotes one to a purchase with a shared task and journal.
function installRadar({call,dialog,body,open,msg,catalog,brief,boardFields,initial}) {
  const phases = {queued:'В очереди',specs:'Изучение ТЗ',pricing:'Поиск цен',checking:'Проверка',ready:'К решению'};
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
    heading.textContent=archived?'Исключённые тендеры':'Тендеры';
    refilter();
  },'btn feed-archive');
  archiveFilter.append(icon('exclude'),'Исключённые',archiveCount);
  archiveFilter.setAttribute('aria-pressed','false');
  archiveFilter.title='Показать или скрыть исключённые тендеры';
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
        await call('feed_exclude',{id:row.id,excluded:!restore});
        if(drawer.id()===row.id)drawer.close();
        if(mode==='feed')await reload(true);
        toast(restore?'Тендер возвращён из архива':'Тендер исключён из проверки изменений');
      }catch(e){toast(e.message);}
      finally{archiving.delete(row.id);action.disabled=false;}
    },restore?'btn feed-restore':'ghost feed-exclude');
    action.disabled=busy||archiving.has(row.id);
    action.append(icon(restore?'restoreTender':'exclude'));
    if(restore)action.append('Вернуть');
    action.title=restore?'Вернуть из архива':'Исключить из ленты и проверки изменений';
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
      if(mode)reload();
    }
  }
  function showResearchCard(record,linkedTask){
    const task=primary(record)||linkedTask||record.task;
    if(record.destination){
      leave();
      setProject(record.destination,'local');
    }else if(record.in_research!==false)show('kanban');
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
  const baseApi=api;
  api=async(method,path,payload,board)=>{
    const move=/^\/tasks\/(\d+)\/move$/.exec(path);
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
    const node=nativeCard(task,all,row);
    if(task.purchase_stage){
      const stage=el('span',{class:'tag purchase-stage','data-stage':task.purchase_stage},
        el('span',{class:'phase-dot','aria-hidden':true}),catalog.stageTitle(task.purchase_stage));
      if(row)node.append(stage);
      else{
        node.append(el('div',{class:'research-meta'},stage));
        const facts=purchaseFacts(task.purchase_details||{});
        if(facts)node.append(el('small',{class:'feed-sub'},facts));
      }
      boardFields.decorate(node,'purchases',task.purchase_details?.id);
    }
    const r=state.on==='local'&&researchMap.byTask.get(task.id);
    if(state.on==='local'&&(r||task.project==='zakupki'))draggablePurchase(node,r?{...key(r),moveFromResearch:mode==='kanban'}:{task:task.id});
    if(!r)return node;
    if(!r.in_research){
      if(!task.purchase_stage&&r.purchase_stage)node.append(el('span',{class:'tag purchase-stage'},catalog.stageTitle(r.purchase_stage)));
      return node;
    }
    const phase=el('span',{class:'tag research-phase','data-phase':r.phase},
      el('span',{class:'phase-dot','aria-hidden':true}),phases[r.phase]);
    if(row)node.append(phase);
    else{
      node.append(el('div',{class:'research-meta'},phase));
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
  let boardError='';
  renderColumns=()=>{
    if(mode!=='kanban')return nativeColumns();
    const board=state.board;
    const tasks=researchTasks(board.tasks,researchMap);
    // Render the native columns even before the first project is created.
    state.board={...board,tasks,done_hidden:0,projects:board.projects.length?board.projects:[{slug:'zakupki'}]};
    try{nativeColumns();}finally{state.board=board;}
    const titles={todo:'Найдено',doing:'В работе',review:'Нужен ответ',done:'К решению'};
    for(const col of document.querySelectorAll('#columns .column')){
      const text=Array.from(col.querySelector('h2').childNodes).find(n=>n.nodeType===3&&n.textContent.trim());
      if(text&&titles[col.dataset.status])text.textContent=titles[col.dataset.status];
    }
    const visible=tasks.length;
    $('#header').replaceChildren(el('h1',{},'Исследования'),el('span',{class:'sub'},String(visible)));
    const ids=new Set(board.tasks.map(t=>t.id));
    const missing=filterQuery()?[]:Array.from(new Map(records.filter(r=>r.in_research&&!ids.has(primary(r)))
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
    researchCount.textContent=String(new Set(records.filter(r=>r.in_research).map(r=>r.source_key??r.id)).size);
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
    heading.textContent=archived?'Исключённые тендеры':'Тендеры';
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
        const hash=JSON.stringify([Math.floor(Date.now()/60000),records.map(r=>[r.id,r.revision,r.purchase_revision,r.in_research,r.destination,r.archived,r.links]),chats?.map(c=>[c.thread,c.phase,c.progress,c.helpers,c.research,c.updated_at,c.delegate])]);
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
      if(archived||snapshot.data)container.append(el('p',{class:'radar-empty'},source.length?'Нет тендеров по этим условиям':archived?'Исключённых тендеров нет':'Открытых закупок нет'));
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
    brief({...researchBrief(r),record:r,back:()=>inspect(r)});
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
      if(showFormula)t.append(el('small',{},'Оферта − затраты'),el('small',{},profitFormula(e.bid_kopecks,e.cost_kopecks,f.profit_kopecks)));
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
  function purchaseFacts(item){
    return [item.price_kopecks!=null?'Цена '+cents(item.price_kopecks):'',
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
    for(const item of related){
      const remove=button('',async()=>{
        if(remove.disabled)return;
        remove.disabled=true;
        try{
          await call('research_link',{...key(r),related:item.id,linked:false});
          if(view.current())await view.refresh();
        }catch(e){if(view.current())view.report(e);}
        finally{remove.disabled=false;}
      },'ghost related-remove');
      remove.append(icon('close'));
      remove.setAttribute('aria-label','Убрать связь с закупкой «'+item.title+'»');
      const row=catalogResult(icon('catalog-purchases'),item.title,purchaseFacts(item)||item.result?.summary||'',catalog.stageTitle(item.stage),()=>inspect(item));
      section.append(el('div',{class:'related-purchase'},row,remove));
    }
    const priced=related.filter(item=>Number.isSafeInteger(item.price_kopecks));
    if(related.length>1&&priced.length){
      const total=priced.reduce((sum,item)=>sum+BigInt(item.price_kopecks),0n);
      const fraction=String(total%100n).padStart(2,'0');
      const amount=(total/100n).toLocaleString('ru-RU')+(total%100n?','+fraction:'')+' ₽';
      const coverage=priced.length<related.length?' · указаны цены '+priced.length+' из '+related.length:'';
      section.append(el('small',{},'Сумма цен связанных закупок '+amount+coverage));
    }
    section.append(actions(button('Привязать закупку',()=>catalog.choosePurchase({title:'Привязать закупку',
      onSelect:add,onCreate:create,onPurchasesBoard:true,exclude:[r.id,...related.map(item=>item.id)]}))));
    return section;
  }
  function phaseEditor(r,view){
    const phase=select('Этап исследования',Object.entries(phases),r.phase);
    phase.onchange=async()=>{
      const next=phase.value;
      if(next===r.phase||phase.disabled||!view.current())return;
      phase.disabled=true;
      try{
        await call('research_update',{...key(r),revision:r.revision,phase:next,
          note:'Этап изменён вручную · '+phases[next],
          next_action:next==='ready'?r.next_action:r.next_action||'Продолжить проверку · '+phases[next]});
      }catch(error){
        phase.value=r.phase;phase.disabled=false;
        if(view.current())view.report(error);
        return;
      }
      try{await refreshLinks();}
      catch(error){if(view.current())view.report(error);}
      if(view.current())await view.refresh();
    };
    return phase;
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
    const available=boards.filter(p=>!linked.has(p.slug));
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
  function renderStudy(box,r,view,group){
    const placements=group&&purchasePlacements(group.purchase,group,view);
    const controls=view.controls||el('div',{class:'props study-controls'});
    controls.replaceChildren();
    if(!group||group.in_research)controls.append('Этап',el('span',{},phaseEditor(r,view)));
    if(placements)controls.append('Доска',placements);
    if(!view.controls)box.append(controls);
    if(!view.inline&&r.max_sum)box.append(el('p',{},'Начальная цена '+money(r.max_sum)+(r.deadline?' · до '+local(at(r.deadline),true)+' МСК':'')));
    if(r.estimate)box.append(result(r,true),el('p',{},'Оферта '+cents(r.estimate.bid_kopecks)+' · Расходы '+cents(r.estimate.cost_kopecks)+' · Позиций '+r.estimate.priced+' из '+r.estimate.total));
    if(r.risks)box.append(el('h4',{class:'urgent'},'Риски'),el('p',{},r.risks));
    if(r.next_action&&(!group||group.in_research))box.append(el('h4',{},'Следующий шаг'),el('p',{},r.next_action));
    if(view.inline)tabs.purchases.replaceChildren(relatedPurchases(r,view));
    else box.append(relatedPurchases(r,view));
    if(!view.inline)boardFields.editor(box,'research',r.id);
    if(r.history.length)box.append(el('h4',{},'История исследования'));
    for(const entry of r.history){
      const event=el('div',{class:'history-entry'},
        el('small',{},local(Date.parse(entry.recorded_at),true)+' · '+(entry.comment?'Ваш комментарий · ':'')+phases[entry.phase]),
        journalNote(entry.note));
      if(entry.estimate)event.append(el('small',{},'Цены '+entry.estimate.priced+' из '+entry.estimate.total+' · расходы '+cents(entry.estimate.cost_kopecks)));
      box.append(event);
    }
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
      box.replaceChildren(el('h3',{},item.title),actions(link('Источник ↗',item.url)));
      const facts=purchaseFacts(item);
      if(facts)box.append(el('p',{},facts));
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
      const details=actions(button(record?'Изменить тендер':'Изменить закупку',()=>catalog.edit(target)),
        button('Договоры и документы',()=>catalog.files(target)),
        task?button('Обсуждение задачи',async()=>{dialog.close();await openTask(task);}):null);
      if(!record){
        const start=button('Начать исследование',async()=>{
          start.disabled=true;
          try{
            const saved=await call('research_enqueue',key(item));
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
  $('#p-title').after(studySummary);
  const studyControls=el('div',{class:'study-controls'});
  $('#p-status').parentElement.after(studyControls);
  const studyContent=el('div',{class:'radar-detail'});
  const studyDetails=el('section',{class:'section research-drawer-details',hidden:true},studyContent);
  const taskDocuments=$('#task-documents');
  taskDocuments.before(studyDetails);
  let studyTask,studyRevision,studyPurchaseRevision,studyRequest=0;
  async function refreshStudy(){
    const task=studyTask;
    const record=researchMap.byTask.get(task);
    if(!record)return;
    const request=++studyRequest;
    studyRevision=record.revision;studyPurchaseRevision=record.purchase_revision;
    const current=()=>state.task===task&&taskPanel.classList.contains('shown')&&
      request===studyRequest;
    try{
      const [research,groups]=await Promise.all([call('research_get',key(record)),call('purchase_groups',key(record))]);
      if(!current())return;
      studyRevision=research.revision;
      const group=groups.items[0];
      const view={inline:true,controls:studyControls,current,refresh:refreshStudy,report:e=>toast(e.message)};
      const actionsRow=group?actions(button('Изменить тендер',()=>catalog.edit({...group.purchase,task,isTender:true}))):null;
      studyContent.replaceChildren();
      if(actionsRow)studyContent.append(actionsRow);
      renderStudy(studyContent,research,view,group);
    }catch(e){
      if(!current())return;
      studyControls.replaceChildren();
      for(const pane of [studyContent,tabs.purchases]){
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
  function taskTools(){
    const r=researchMap.byTask.get(state.task);
    team.commentHint(r);
    const next=r&&state.on==='local'&&taskPanel.classList.contains('shown')?state.task:null;
    const facts=next?[r.number&&'Тендер № '+r.number,r.customer,r.max_sum&&money(r.max_sum),
      r.deadline&&'до '+local(at(r.deadline),true)+' МСК'].filter(Boolean).join(' · '):'';
    const stage=r?.purchase_stage&&catalog.stageTitle(r.purchase_stage);
    renderResearchSummary(studySummary,next?r:null,phases[r?.phase],next?team.activity(r):'',facts,stage);
    if(studyTask!==next){
      studyTask=next;studyRevision=null;studyRequest++;
      tabs.study(!!next,pane=>team.tenderNotes(pane,r));
      if(next)tabs.files.append(taskDocuments);
      else studyDetails.after(taskDocuments);
      studyControls.replaceChildren();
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
    if(next&&(studyRevision==null||r.revision>studyRevision||studyPurchaseRevision!==r.purchase_revision))refreshStudy();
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
  const team=installTeam({call,brief,catalog,dialog,body,open,msg,boardFields,leaveBoard:leave,inspect,
    refresh:()=>refreshLinks().catch(e=>toast(e.message)),phases});
  const tabs=brief.installTaskChat(taskPanel,task=>researchMap.byTask.get(task));
  catalog.setPurchaseOpener(inspect);
  catalog.setPurchaseSaved(async(saved,task)=>{
    const current=researchMap.byTask.get(state.task);
    if(!current&&mode!=='feed')return;
    const editing=state.task===task&&current?.id===saved.id;
    await refreshLinks();
    if(editing&&state.task===task&&mode==='kanban'&&!researchMap.primary.has(task))closeTask();
  });
  catalog.setPurchasesBoardOpener(openPurchases);
  installProcurementSettings({call,button,reload});
  // Kanzo rebuilds the sidebar on refresh. Keep built-in views next to the
  // project rows and reuse the original create button and its handlers.
  const nav=$('#nav');
  nav.setAttribute('aria-label','Доски');
  async function dropPurchase(source,destination){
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
  });
  const createBoard=$('#new-project-toggle');
  createBoard.setAttribute('aria-label',tr('New project'));
  createBoard.replaceChildren(createBoard.firstElementChild);
  const headingRow=el('div',{class:'boards-heading'},
    el('span',{class:'boards-label'},tr('Projects')),createBoard);
  const nativeNav=renderNav;
  renderNav=()=>{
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
