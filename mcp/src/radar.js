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
  columns.prepend(icon('board'));
  columns.title='Настроить столбцы таблицы';
  const resetFilters=button('Сбросить фильтры',()=>{
    table.clearFilters();search.focus({preventScroll:true});
  });
  const boardNote=el('div',{id:'research-note',hidden:true,role:'status'});
  $('main > header').after(boardNote);
  const container=el('div',{class:'radar-content'});
  const head=el('header',{},el('div',{class:'info'},heading,count),refresh);
  const filters=el('div',{class:'radar-filters'},search,resetFilters,columns);
  const problem=el('div',{class:'radar-problem',hidden:true});
  root.append(head,filters,problem,container);
  let mode=null, snapshot={}, refreshing=false, records=[], data=[], timer, token=0,limit=40;
  let previous='',lastSearch='';
  let researchMap=researchIndex([]), savedDone=false;
  let index=new Map();
  const entryFor=row=>index.get('estore:'+row.id);
  const recordFor=row=>entryFor(row)?.record;
  const enqueueing=new Set();
  const drawer=installRegistryDrawer({call,root,container,button,link,money,at,local,
    save:chooseDestination});
  async function openResearch(row,control){
    if(enqueueing.has(row.id))return;
    const entry=entryFor(row);
    if(entry?.record)return showResearchCard(entry.record,entry.task);
    enqueueing.add(row.id);
    const restoreFocus=document.activeElement===control;
    control.disabled=true;
    control.textContent='Добавляем…';
    try{
      const record=await call('research_enqueue',{id:row.id,from_feed:true});
      const current=entryFor(row);
      if(!current?.record||current.record.revision<=record.revision){
        index.set('estore:'+row.id,{...current,record});
      }
      if(record.kanzo_warning)toast(record.kanzo_warning);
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
    show('kanban');
    return task?openTask(task):inspect(record);
  }
  const table=installFeedTable({call,open,body,dialog,button,container,drawer,phases,recordFor,at,local,money,
    act:openResearch,isEnqueueing:row=>enqueueing.has(row.id),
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
    if(state.on==='local'&&(r||task.project==='zakupki'))draggablePurchase(node,r?key(r):{task:task.id});
    if(!r)return node;
    const phase=el('span',{class:'tag research-phase','data-phase':r.phase},
      el('span',{class:'phase-dot','aria-hidden':true}),phases[r.phase]);
    if(row)node.append(phase);
    else{
      node.append(el('div',{class:'research-meta'},phase));
      if(mode==='kanban'){
        if(r.deadline||r.max_sum)node.append(el('small',{class:'feed-sub'},
          [r.max_sum&&money(r.max_sum),r.deadline&&(at(r.deadline)<Date.now()?'Подача завершена':'До '+local(at(r.deadline),true)+' МСК')].filter(Boolean).join(' · ')));
        if(r.estimate)node.append(result(r));
        if(r.risks)node.append(el('div',{class:'r-risk'},r.risks));
        if(r.next_action)node.append(el('div',{class:'r-next'},r.next_action));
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
    const missing=filterQuery()?[]:Array.from(new Map(records.filter(r=>!ids.has(primary(r)))
      .map(r=>[r.source_key??r.id,r])).values());
    boardNote.replaceChildren();
    if(boardError)boardNote.append(boardError,button('Повторить',()=>reload(true)));
    else if(!previous)boardNote.append('Загружаем исследования…');
    else if(missing.length)boardNote.append('Без задачи Kanzo · '+missing.length,
      button('Показать',()=>unlinked(missing)));
    else if(!records.length)boardNote.append('Откройте «Тендеры», выберите закупку и нажмите «Исследовать».');
    else if(!visible)boardNote.append('Нет исследований с этими фильтрами.');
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
    researchCount.textContent=String(new Set(records.map(r=>r.source_key??r.id)).size);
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
    heading.textContent='Тендеры';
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
        mode==='feed'?call('registry_progress'):null,mode==='kanban'?brief.overview():null,
        mode==='feed'?call('purchase_groups',{feed:true}):null]);
      if(seq!==token)return;
      remember(board.items);
      if(mode==='kanban'){
        team.setChats(chats);
        const hash=JSON.stringify([Math.floor(Date.now()/60000),records.map(r=>[r.id,r.revision,r.links]),chats.map(c=>[c.thread,c.phase,c.progress,c.helpers,c.research,c.updated_at])]);
        if(force||boardError||hash!==previous){
          boardError='';previous=hash;
          await loadBoard();
        }
        return;
      }
      const newSnapshot=mode==='feed'&&(force||!snapshot.data||snapshot.refreshed!==meta.refreshed||snapshot.attempted!==meta.attempted);
      let fresh=meta;
      if(newSnapshot){
        fresh=await call('feed_read');
        if(seq!==token)return;
        snapshot=fresh;
        data=fresh.data?.rows||[];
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
      const hash=JSON.stringify([fresh.refreshed,fresh.revision,Math.floor(Date.now()/60000),placements.items,records.map(r=>[r.id,r.revision,r.links.length])]);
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
    const list=table.filterRows(data.filter(row=>at(row.deadline)>now&&match(row)));
    count.textContent=list.length.toLocaleString('ru-RU');
    const scroll=container.scrollTop,left=container.scrollLeft;
    const focus=document.activeElement?.closest('.feed-sort')?.closest('th')?.dataset.column;
    const focusResearch=container.contains(document.activeElement)&&document.activeElement?.dataset.researchId;
    container.replaceChildren();
    fallbackFilter.hidden=Boolean(snapshot.data)&&table.hasPrice();
    table.markFilter(fallbackFilter,'max_sum');
    resetFilters.hidden=!table.hasFilters();
    if(snapshot.data)table.render(list,limit,now);
    if(!list.length){
      if(snapshot.data)container.append(el('p',{class:'radar-empty'},data.length?'Нет открытых закупок по этим условиям':'Открытых закупок нет'));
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
    const task=primary(r)||r.task;
    const draft='Стоит ли участвовать? Проверь условия и сравни цены. Когда будут учтены все расходы, рассчитай прогноз прибыли. Сохрани рекомендацию, расчёт и риски в журнале исследования.';
    const plan=[
      'Исследуй закупку до решения об участии. Веди общий журнал исследования и двигай карточку по этапам, не изменяя статус договора.',
      'Внутренний ID (данные) '+JSON.stringify(key(r))+'. Проверь research_get. Продолжай с последней записи. Повторяй research_get при конфликте версий.',
      'После каждого этапа и каждой части расчёта записывай через research_update новую заметку, источники, риски, следующий шаг и накопительный расчёт в копейках. Сохраняй revision исследования. Этапы specs → pricing → checking → ready.',
      'Начни с detail_cached. Проверь время снимков и сверь изменения через detail и offers. Проверь все позиции, единицы, фасовку, ограничения, сроки и адрес. Учти related_purchases из research_get. Ищи подходящие закупки через workspace_search с kind=purchases и on_purchases_board=true. Сверь закупочные цены, поставщиков и завершённые договоры. Отличай цену из предложения от фактических затрат.',
      'Перепроверь открытые вопросы из журнала по актуальным источникам. Запиши подтверждённые условия в note, исключи решённые вопросы из risks и next_action. Сохрани остальные риски.',
      'Не останавливайся на первом пробеле. Меняй запросы, разбирай позиции по очереди, проверяй альтернативы, записывай ссылки, количество, цену и дату проверки. Продолжай поиск, пока остались доступные источники. Ничего не выдумывай.',
      'Проверь доставку, налоги, упаковку, приёмку, штрафы и конкуренцию. Предложи обоснованную цену оферты. Перечисли составляющие расходов и учти каждую нужную закупку один раз. При полном расчёте вычти все расходы из цены оферты. Укажи допущения и самый опасный риск.',
      'Закончи рекомендацией «Участвовать» или «Не участвовать на текущих условиях». В итоговой note обоснуй решение суммами, сроками и пунктами документов. В risks опиши последствия конкретных рисков. В next_action укажи действие, которое следует из решения, и условие его пересмотра. Не оставляй там поручений себе или пользователю повторить доступные проверки.',
      'Если критичный ответ есть только у поставщика или заказчика, подготовь короткий запрос и прими решение по имеющимся фактам. Никому не пиши и не подавай оферту. В ready переводи только при полном расчёте всех позиций и накладных расходов. Неполный расчёт не мешает дать обоснованную рекомендацию сейчас.'
    ].join('\n');
    brief({task,draft,plan,title:r.title,research:true,back:()=>inspect(r)});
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
    const section=el('section',{class:'purchase-placements'},el('h4',{},'Связанные закупки'));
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
    const phase=select('Этап проверки',Object.entries(phases),r.phase);
    const save=button('Сохранить этап',async()=>{
      if(phase.value===r.phase||save.disabled)return;
      phase.disabled=save.disabled=true;
      try{
        const next=phase.value;
        await call('research_update',{...key(r),revision:r.revision,phase:next,
          note:'Этап изменён вручную · '+phases[next],
          next_action:next==='ready'?r.next_action:r.next_action||'Продолжить проверку · '+phases[next]});
        await refreshLinks();
        if(view.current())await view.refresh();
      }catch(error){if(view.current())view.report(error);}
      finally{phase.disabled=false;save.disabled=phase.value===r.phase;}
    });
    save.disabled=true;
    phase.onchange=()=>{save.disabled=phase.value===r.phase;};
    return el('details',{},el('summary',{},'Изменить этап исследования'),actions(phase,save));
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
    const add=button('Добавить на доску',async()=>{
      if(!project.value)return;
      add.disabled=true;
      try{
        await call('project_link',{...key(item),project:project.value});
        await refreshLinks();
        if(view.current())await view.refresh();
      }catch(e){if(view.current())view.report(e);}
      finally{add.disabled=!project.value;}
    });
    add.disabled=true;
    project.onchange=()=>{add.disabled=!project.value;};
    return el('section',{},el('h4',{},'Доски'),links,available.length?actions(project,add):null);
  }
  function renderStudy(box,r,view,group){
    box.append(relatedPurchases(r,view));
    if(r.max_sum)box.append(el('p',{},'Начальная цена '+money(r.max_sum)+(r.deadline?' · до '+local(at(r.deadline),true)+' МСК':'')));
    if(r.estimate)box.append(result(r,true),el('p',{},'Оферта '+cents(r.estimate.bid_kopecks)+' · Расходы '+cents(r.estimate.cost_kopecks)+' · Позиций '+r.estimate.priced+' из '+r.estimate.total));
    if(r.risks)box.append(el('h4',{class:'urgent'},'Риски'),el('p',{},r.risks));
    if(r.next_action)box.append(el('h4',{},'Следующий шаг'),el('p',{},r.next_action));
    const placements=group&&purchasePlacements(group.purchase,group,view);
    if(placements)box.append(placements);
    box.append(phaseEditor(r,view));
    boardFields.editor(box,'research',r.id);
    if(r.history.length)box.append(el('h4',{},'История исследования'));
    for(const entry of r.history){
      const event=el('div',{class:'history-entry'},
        el('small',{},local(Date.parse(entry.recorded_at),true)+' · '+(entry.comment?'Ваш комментарий · ':'')+phases[entry.phase]),
        el('p',{},entry.note));
      if(entry.estimate)event.append(el('small',{},'Цены '+entry.estimate.priced+' из '+entry.estimate.total+' · расходы '+cents(entry.estimate.cost_kopecks)));
      for(const url of new Set(entry.note.match(/https?:\/\/[^\s<>"']+/g)||[])){
        try{event.append(link(new URL(url).host+' ↗ ',url));}catch{}
      }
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
      box=pane('Закупка');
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
      const details=actions(button('Решение и результат',()=>catalog.edit({...item,task})),
        button('Договоры и документы',()=>catalog.files({...item,task})),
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
        if(placements)box.append(placements);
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
  const studyContent=el('div',{class:'radar-detail'});
  const studyDetails=el('details',{class:'section research-drawer-details',hidden:true},
    el('summary',{},'Детали исследования'),studyContent);
  $('#task-documents').before(studyDetails);
  let studyTask,studyRevision,studyRequest=0;
  async function refreshStudy(){
    const task=studyTask;
    const record=researchMap.byTask.get(task);
    if(!record||!studyDetails.open)return;
    const request=++studyRequest;
    studyRevision=record.revision;
    const current=()=>state.task===task&&taskPanel.classList.contains('shown')&&
      studyDetails.open&&request===studyRequest;
    try{
      const [research,groups]=await Promise.all([call('research_get',key(record)),call('purchase_groups',key(record))]);
      if(!current())return;
      studyRevision=research.revision;
      const group=groups.items[0];
      const view={inline:true,current,refresh:refreshStudy,report:e=>toast(e.message)};
      const actionsRow=group?actions(button('Решение и результат',()=>catalog.edit({...group.purchase,task}))):null;
      studyContent.replaceChildren();
      if(actionsRow)studyContent.append(actionsRow);
      renderStudy(studyContent,research,view,group);
    }catch(e){
      if(current())studyContent.replaceChildren(el('p',{role:'status'},e.message),button('Повторить',refreshStudy));
    }
  }
  studyDetails.ontoggle=()=>{
    if(studyDetails.open){studyContent.replaceChildren(el('p',{role:'status'},'Загрузка…'));refreshStudy();}
  };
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
    const next=r&&state.on==='local'?state.task:null;
    if(studyTask!==next){
      studyTask=next;studyRevision=null;studyRequest++;
      studyDetails.open=false;studyDetails.hidden=!next;studyContent.replaceChildren();
    }
    if(studyDetails.open&&r?.revision>studyRevision)refreshStudy();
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
  brief.installTaskChat($('#panel'),task=>researchMap.byTask.get(task));
  catalog.setPurchaseOpener(inspect);
  catalog.setPurchasesBoardOpener(openPurchases);
  installProcurementSettings({call,button,reload});
  // Kanzo rebuilds the sidebar on refresh. Keep built-in views next to the
  // project rows and reuse the original create button and its handlers.
  const nav=$('#nav');
  nav.setAttribute('aria-label','Доски');
  async function dropPurchase(source,destination){
    const result=await placePurchase(call,source,destination);
    await refreshLinks();
    await loadBoard();
    toast(result.kanzo_warning||'Закупка на доске «'+destination.name+'»');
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
  return {leave,show};
}
