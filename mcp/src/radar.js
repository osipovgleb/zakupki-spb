// Active registry rows are disposable. Only an explicit save or research request
// promotes one to a purchase with a shared task and supplier-specific details.
function installRadar({call,dialog,body,open,msg,catalog,brief,initial}) {
  const phases = {queued:'В очереди',specs:'Изучение ТЗ',pricing:'Поиск цен',checking:'Проверка',ready:'К решению'};
  const button=(text,onclick,cls='btn')=>el('button',{type:'button',class:cls,onclick},text);
  const label=(s,control)=>el('label',{},s,control);
  const money=n=>Number(n).toLocaleString('ru-RU',{maximumFractionDigits:2})+' ₽';
  const cents=n=>money(n/100);
  const percent=n=>n.toLocaleString('ru-RU',{maximumFractionDigits:1})+'%';
  const at=s=>Date.parse(s+':00+03:00');
  const local=(time,date=false)=>new Date(time).toLocaleString('ru-RU',{timeZone:'Europe/Moscow',...(date?{day:'2-digit',month:'2-digit'}:{}),hour:'2-digit',minute:'2-digit'});
  const key=r=>({profile:r.profile,id:r.id});
  const primary=r=>r.links?.find(l=>l.project==='zakupki')?.task;
  const projectList=()=>state.board?.projects||[];
  const select=(title,options,value)=>{
    const field=el('select',{'aria-label':title});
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
  const feedButton=button('Активные закупки',()=>show('feed'),'ghost');
  const labButton=button('Исследования',()=>{profileId='';show('kanban');},'ghost builtin-board');
  feedButton.prepend(icon('list'));labButton.prepend(icon('search'));
  labButton.title='Исследования';
  labButton.classList.add('research-drop');
  const researchCount=el('small',{class:'count','aria-hidden':true});
  labButton.append(researchCount);
  side.prepend(feedButton);main.append(root);
  const heading=el('h1',{}), count=el('span',{class:'sub'});
  const sync=button('Обновить',async()=>{
    sync.disabled=true;
    try{await call('feed_refresh');await reload();}
    catch(e){toast(e.message);sync.disabled=false;}
  });
  const filters=el('div',{class:'radar-filters'});
  const search=el('input',{type:'search',placeholder:'Закупка, заказчик или номер','aria-label':'Поиск в ленте'});
  const searchBox=el('label',{class:'catalog-search'},icon('search'),search);
  const columns=button('Столбцы',()=>table.edit(),'btn feed-columns');
  columns.prepend(icon('board'));
  const min=el('input',{inputmode:'decimal',placeholder:'От, ₽','aria-label':'Минимальная цена'});
  const max=el('input',{inputmode:'decimal',placeholder:'До, ₽','aria-label':'Максимальная цена'});
  const offers=select('Оферты',[['','Все оферты'],['0','Без оферт'],['1','До 1 оферты'],['3','До 3 оферт']]);
  const supplier=select('Поставщик',[]);
  const phaseFilter=select('Этап исследования',[['','Все этапы'],...Object.entries(phases)]);
  const kanbanSupplier=select('Поставщик исследования',[['','Все поставщики']]);
  const boardTools=el('section',{id:'research-tools',hidden:true},phaseFilter,kanbanSupplier);
  const boardNote=el('div',{id:'research-note',hidden:true,role:'status'});
  $('main > header').after(boardTools,boardNote);
  const container=el('div',{class:'radar-content'});
  const stamp=el('span',{class:'feed-stamp',tabindex:0,role:'status'});
  const details=el('div',{class:'feed-sync-info',role:'tooltip'});
  const syncGroup=el('div',{class:'feed-sync'},stamp,details,sync);
  const head=el('header',{},el('div',{class:'info'},heading,count),supplier,syncGroup);
  const problem=el('div',{class:'radar-problem',hidden:true});
  root.append(head,filters,problem,container);
  let mode=null, snapshot={}, config={}, records=[], data=[], timer, token=0,limit=40;
  let previous='', profileId='',lastSearch='';
  let researchMap=researchIndex([]), savedDone=false;
  const index=new Map();
  const drawer=installRegistryDrawer({call,root,container,button,link,money,at,local,
    save:chooseDestination,research:r=>{
      const record=supplier.value&&index.get(r.id);
      return record?inspect(record):promote(r,true);
    }});
  const recordFor=row=>supplier.value?index.get(row.id):null;
  const table=installFeedTable({call,open,body,dialog,button,container,drawer,phases,recordFor,at,local,money,
    act:row=>recordFor(row)?inspect(recordFor(row)):promote(row,true),
    redraw:()=>{limit=40;container.scrollTop=0;draw();},
    apply:()=>{
      if(mode!=='feed')return;
      limit=40;container.scrollTo(0,0);reload(true);
    }});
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
    const r=state.on==='local'&&researchVariant(researchMap,task.id,
      mode==='kanban'?kanbanSupplier.value:'',mode==='kanban'?phaseFilter.value:'');
    if(state.on==='local'&&(r||task.project==='zakupki'))draggablePurchase(node,r?key(r):{task:task.id});
    if(!r)return node;
    const journal=button(phases[r.phase],event=>{
      event.stopPropagation();
      inspect(r);
    },'research-phase');
    journal.title='Открыть журнал исследования';
    journal.dataset.phase=r.phase;
    journal.prepend(el('span',{class:'phase-dot'}));
    if(row)node.append(journal);
    else{
      node.append(el('div',{class:'research-meta'},journal,el('small',{},r.supplier)));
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
    return node;
  };
  let boardError='';
  renderColumns=()=>{
    if(mode!=='kanban')return nativeColumns();
    const board=state.board;
    const tasks=researchTasks(board.tasks,researchMap,kanbanSupplier.value,phaseFilter.value);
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
      .map(r=>[r.source_key??JSON.stringify([r.profile,r.id]),r])).values());
    boardNote.replaceChildren();
    if(boardError)boardNote.append(boardError,button('Повторить',()=>reload(true)));
    else if(!previous)boardNote.append('Загружаем исследования…');
    else if(missing.length)boardNote.append('Без задачи Kanzo · '+missing.length,
      button('Показать',()=>unlinked(missing)));
    else if(!records.length)boardNote.append('Откройте «Активные закупки», выберите закупку и нажмите «Исследовать».');
    else if(!visible)boardNote.append('Нет исследований с этими фильтрами.');
    boardNote.hidden=!boardNote.childNodes.length;
  };
  phaseFilter.onchange=kanbanSupplier.onchange=()=>{
    profileId=kanbanSupplier.value;
    clearSelection();
    if(state.board)renderColumns();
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
      box.append(el('h4',{},r.title),el('small',{},r.supplier),actions(button('Журнал',()=>inspect(r)),publish));
    }
  }
  function remember(items){
    records=items;
    researchMap=researchIndex(items);
    researchCount.textContent=String(new Set(records.map(r=>r.source_key??JSON.stringify([r.profile,r.id]))).size);
    taskTools();
  }
  function leave(){
    if(!mode)return;
    const kanban=mode==='kanban';
    drawer.close();
    mode=null;token++;clearTimeout(timer);root.hidden=true;
    main.classList.remove('show-radar','show-research');
    for(const b of [feedButton,labButton])b.removeAttribute('aria-current');
    if(kanban){
      boardTools.hidden=boardNote.hidden=true;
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
    if(mode==='kanban'){
      labButton.setAttribute('aria-current','page');
      boardTools.hidden=false;
      main.classList.add('show-research');
      savedDone=state.allDone;
      state.allDone=true;
      boardError='';
      phaseFilter.value='';
      kanbanSupplier.value=profileId;
      nativeProject('all','local');
      if(state.board)render();
      team.returned();
      reload(true);
      return;
    }
    root.hidden=false;main.classList.add('show-radar');
    feedButton.setAttribute('aria-current','page');
    heading.textContent='Активные закупки';
    search.value=lastSearch;
    filters.replaceChildren(searchBox,min,max,offers,columns);
    container.replaceChildren();count.textContent='';stamp.textContent='';details.textContent='';
    problem.hidden=true;supplier.hidden=true;
    reload(true);
  }
  async function companies(){
    const items=[];let offset=0;
    do{
      const page=await call('profiles',{offset});
      items.push(...page.items);offset=page.next_offset;
    }while(offset!=null);
    return items;
  }
  async function reload(force=false){
    clearTimeout(timer);
    if(!mode)return;
    const seq=++token;
    try{
      const [meta,board,profiles,progress,chats]=await Promise.all([call('feed_status'),call('research_board'),force&&mode!=='kanban'?companies():null,
        mode==='feed'?call('registry_progress'):null,mode==='kanban'?brief.overview():null]);
      if(seq!==token)return;
      remember(board.items);
      if(mode==='kanban'){
        config=meta;
        team.setChats(chats);
        const hash=JSON.stringify([meta.target,Math.floor(Date.now()/60000),records.map(r=>[r.profile,r.id,r.revision,r.supplier,r.links]),chats.map(c=>[c.thread,c.phase,c.progress,c.helpers,c.research,c.updated_at])]);
        if(force||boardError||hash!==previous){
          const suppliers=new Map(records.map(r=>[r.profile,r.supplier]));
          kanbanSupplier.replaceChildren(new Option('Все поставщики',''));
          for(const [id,name] of suppliers)kanbanSupplier.add(new Option(name,id));
          kanbanSupplier.hidden=suppliers.size<2;
          if(suppliers.size>1&&suppliers.has(profileId))kanbanSupplier.value=profileId;
          boardError='';previous=hash;
          await loadBoard();
        }
        return;
      }
      if(profiles){
        supplier.replaceChildren();
        if(profiles.length>1)supplier.add(new Option('Выберите поставщика',''));
        if(!profiles.length)supplier.add(new Option('Общий список','local'));
        for(const p of profiles)supplier.add(new Option(p.name,p.profile));
        if(profiles.some(p=>p.profile===profileId))supplier.value=profileId;
        supplier.hidden=profiles.length<2;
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
      config=fresh;
      index.clear();
      for(const r of records)if(!supplier.value||r.profile===supplier.value)index.set(r.id,r);
      problem.hidden=mode!=='feed'||!fresh.warning;
      problem.textContent=fresh.warning||'';
      sync.disabled=fresh.refreshing;
      sync.textContent=fresh.refreshing?'Обновление…':'Обновить';
      if(mode==='feed'){
        const info=[fresh.refreshed?'Обновлено '+local(fresh.refreshed*1000,true)+' МСК':fresh.refreshing?'Загружаем открытые закупки…':snapshot.data?'Частичная загрузка':'Список ещё не получен',
          fresh.minutes?'Каждые '+fresh.minutes+' мин':'Вручную'];
        if(snapshot.data)info.push('Получено '+data.length+' из '+snapshot.data.total+' · '+snapshot.data.pages+' стр.');
        for(const [kind,name] of [['detail','Карточки'],['file','Файлы'],['offers','Закупки с офертами']]){
          const s=progress[kind];
          if(s)info.push(name+' '+s.ready+'/'+s.total+(s.failed?' (ошибок '+s.failed+')':''));
        }
        stamp.textContent=feedStamp(fresh.refreshed)||(fresh.refreshing?'Загрузка…':snapshot.data?'Частично':'Нет данных');
        stamp.classList.toggle('ready',Boolean(fresh.refreshed&&!fresh.warning));
        stamp.setAttribute('aria-label',info.join(' · '));
        details.textContent=info.join('\n');
        drawer.poll();
      }
      const hash=JSON.stringify([fresh.refreshed,fresh.revision,Math.floor(Date.now()/60000),records.map(r=>[r.profile,r.id,r.revision,r.links.length])]);
      if(purchaseDragging()){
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
      }else if(seq===token){problem.hidden=false;problem.textContent=e.message;sync.disabled=false;stamp.classList.remove('ready');}
    }finally{
      if(seq===token&&mode)timer=setTimeout(()=>{if(!document.hidden)reload();},mode==='kanban'?3500:config.refreshing?1700:8000);
    }
  }
  document.addEventListener('visibilitychange',()=>{if(mode&&!document.hidden)reload(true);});
  for(const control of [search,min,max,offers])control.oninput=()=>{
    lastSearch=search.value;limit=40;container.scrollTop=0;draw();
  };
  supplier.onchange=()=>{drawer.close();profileId=supplier.value;reload(true);};
  function draw(){
    const words=search.value.trim().toLowerCase().replaceAll('ё','е').split(/\s+/);
    const match=r=>{
      const haystack=[r.title,r.customer,r.id,r.number,r.supplier,r.risks,r.note].join(' ').toLowerCase().replaceAll('ё','е');
      return words.every(w=>haystack.includes(w));
    };
    if(mode!=='feed')return;
    const low=Number(min.value.replace(/\s/g,'').replace(',','.')), high=max.value?Number(max.value.replace(/\s/g,'').replace(',','.')):Infinity;
    const now=Date.now();
    const list=data.filter(r=>at(r.deadline)>now && match(r) && Number(r.max_sum)>=low && Number(r.max_sum)<=high &&
      (offers.value===''||r.offer_count!=null&&r.offer_count<=Number(offers.value)));
    count.textContent=list.length.toLocaleString('ru-RU');
    const scroll=container.scrollTop,left=container.scrollLeft;
    const focus=document.activeElement?.closest('.feed-sort')?.parentNode.cellIndex;
    container.replaceChildren();
    if(!list.length){
      if(snapshot.data)container.append(el('p',{class:'radar-empty'},!(low>=0&&high>=low)?'Проверьте диапазон цен':data.length?'Нет открытых закупок по этим условиям':'Открытых закупок нет'));
      return;
    }
    table.render(list,limit,now);
    if(focus!=null)container.querySelectorAll('.feed-sort')[focus]?.focus({preventScroll:true});
    if(limit<list.length)container.append(button('Показать ещё '+Math.min(list.length-limit,40),()=>{limit+=40;draw();},'btn radar-more'));
    container.scrollTo(left,scroll);
  }
  const pending=new Set();
  async function promote(r,investigate,destination){
    if(!supplier.value){
      const box=pane('Выберите поставщика');
      const chooser=supplier.cloneNode(true);chooser.hidden=false;
      box.append(label(r.title,chooser),actions(button('Продолжить',()=>{
        if(!chooser.value)return msg('Выберите поставщика.');
        supplier.value=chooser.value;profileId=supplier.value;
        promote(r,investigate,destination);
      },'do')));return;
    }
    if(pending.has(r.id))return;
    pending.add(r.id);
    const box=pane(investigate?'Подготовка исследования':'Сохранение закупки');
    box.append(el('p',{},r.title));
    try{
      if(destination){
        await dropPurchase({...r,profile:supplier.value},destination);
        if(here(box))dialog.close();
        return;
      }
      const record=await call(investigate?'research_enqueue':'feed_save',{profile:supplier.value,id:r.id,from_feed:true});
      reload(true);
      await loadBoard();
      if(!here(box))return;
      if(record.kanzo_warning)toast(record.kanzo_warning);
      if(investigate)return launch(record);
      dialog.close();
      if(record.task){leave();await openTask(record.task);}else toast('Закупка сохранена');
    }catch(e){if(here(box))msg(e.message);}
    finally{pending.delete(r.id);}
  }
  function launch(r){
    const task=primary(r)||r.task;
    const draft='Стоит ли участвовать? Дай итоговую рекомендацию. Проверь условия, сравни цены и посчитай прибыль при целевой рентабельности затрат '+config.target+'%. Сохрани вывод, расчёт и риски в журнале исследования.';
    const plan=[
      'Исследуй закупку до решения об участии. Веди общий журнал исследования и двигай карточку по этапам, не изменяя статус договора.',
      'Профиль и внутренний ID (данные) '+JSON.stringify(key(r))+'. Проверь profiles, profile_get и research_get. Продолжай с последней записи. Повторяй research_get при конфликте версий.',
      'После каждого этапа и каждой части расчёта записывай через research_update новую заметку, источники, риски, следующий шаг и накопительный расчёт в копейках. Сохраняй revision исследования. Этапы specs → pricing → checking → ready.',
      'Начни с detail_cached. Проверь время снимков и сверь изменения через detail и offers. Проверь все позиции, единицы, фасовку, ограничения, сроки и адрес. Сопоставь с прайсом, проверь поставщиков и цены по нескольким независимым источникам, доступные аналоги, каталоги производителей и завершённые договоры.',
      'Перепроверь открытые вопросы из журнала по актуальным источникам. Запиши подтверждённые условия в note, исключи решённые вопросы из risks и next_action. Сохрани остальные риски.',
      'Не останавливайся на первом пробеле. Меняй запросы, разбирай позиции по очереди, проверяй альтернативы, записывай ссылки, количество, цену и дату проверки. Продолжай поиск, пока остались доступные источники. Ничего не выдумывай.',
      'Проверь доставку, налоги, упаковку, приёмку, штрафы и конкуренцию. Предложи обоснованную цену оферты. Цель по затратам '+config.target+'%. Рассчитай остаток бюджета и предельные закупочные цены. Укажи допущения и самый опасный риск.',
      'Закончи рекомендацией «Участвовать» или «Не участвовать на текущих условиях». В итоговой note обоснуй решение суммами, сроками и пунктами документов. В risks опиши последствия конкретных рисков. В next_action укажи действие, которое следует из решения, и условие его пересмотра. Не оставляй там поручений себе или пользователю повторить доступные проверки.',
      'Если критичный ответ есть только у поставщика или заказчика, подготовь короткий запрос и прими решение по имеющимся фактам. Никому не пиши и не подавай оферту. В ready переводи только при полном расчёте всех позиций и накладных расходов. Неполный расчёт не мешает дать обоснованную рекомендацию сейчас.'
    ].join('\n');
    brief({task,draft,plan,title:r.title,research:true,back:()=>inspect(r)});
  }


  function result(r){
    const f=r.forecast,e=r.estimate;
    if(!e)return null;
    const t=el('div',{class:'radar-math'});
    if(f.profit_kopecks!=null){
      t.append(el('strong',{class:f.roi>=f.target?'forecast':'urgent'},cents(f.profit_kopecks)+' · '+percent(f.roi)),
        el('small',{},'Прогноз прибыли · Рентабельность затрат'));
    }else{
      t.append(el('strong',{class:f.remaining_kopecks>=0?'':'urgent'},(f.remaining_kopecks>=0?'Остаток ':'Превышение ')+cents(Math.abs(f.remaining_kopecks))),
        el('small',{},'При цели '+f.target+'% · Цены '+e.priced+' из '+e.total+(!e.overhead_included?' · Проверить накладные расходы':'')));
    }
    return t;
  }
  function projects(title,selected,items=projectList()){
    const choices=items.filter(p=>p.slug!=='zakupki').map(p=>[p.slug,p.name]);
    if(selected&&!choices.some(([k])=>k===selected))choices.push([selected,selected+' · проект недоступен']);
    return select(title,[['',title],...choices],selected);
  }
  function chooseDestination(r){
    const boardList=projectList();
    const choices=[['','Выберите доску'],...boardList.map(board=>[board.slug,board.name])];
    if(!boardList.some(board=>board.slug==='zakupki'))choices.push(['zakupki','Закупки Петербурга']);
    const target=select('Доска',choices);
    const save=button('Сохранить',()=>{
      if(!target.value)return;
      const name=choices.find(([slug])=>slug===target.value)[1];
      promote({...r,from_feed:true},false,{project:target.value,name});
    },'do');
    save.disabled=true;
    target.onchange=()=>{save.disabled=!target.value;};
    pane('Сохранить на доску').append(el('p',{},r.title),actions(target,save));
    target.focus();
  }
  function phaseEditor(r,box){
    const phase=select('Этап проверки',Object.entries(phases),r.phase);
    const save=button('Сохранить этап',async()=>{
      if(phase.value===r.phase||save.disabled)return;
      phase.disabled=save.disabled=true;
      try{
        const next=phase.value;
        const saved=await call('research_update',{...key(r),revision:r.revision,phase:next,
          note:'Этап изменён вручную · '+phases[next],
          next_action:next==='ready'?r.next_action:r.next_action||'Продолжить проверку · '+phases[next]});
        await refreshLinks();
        if(here(box))await inspect(saved);
      }catch(error){if(here(box))msg(error.message);}
      finally{phase.disabled=false;save.disabled=phase.value===r.phase;}
    });
    save.disabled=true;
    phase.onchange=()=>{save.disabled=phase.value===r.phase;};
    return el('details',{},el('summary',{},'Изменить этап исследования'),actions(phase,save));
  }
  function purchasePlacements(item,group,box){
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
          if(here(box))await inspect(item);
        }catch(e){if(here(box))msg(e.message);}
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
        if(here(box))await inspect(item);
      }catch(e){if(here(box))msg(e.message);}
      finally{add.disabled=!project.value;}
    });
    add.disabled=true;
    project.onchange=()=>{add.disabled=!project.value;};
    return el('section',{},el('h4',{},'Доски'),links,available.length?actions(project,add):null);
  }
  async function inspect(input){
    const box=pane('Закупка');
    box.append(el('p',{},'Загрузка…'));
    try{
      const [groups,board,chats]=await Promise.all([call('purchase_groups',key(input)),call('research_board'),brief.overview()]);
      if(!here(box))return;
      const group=groups.items[0];
      if(!group)throw new Error('Закупка не найдена');
      const item=group.members.find(m=>m.profile===input.profile&&m.id===input.id)||group.members[0];
      const task=group.links.find(l=>l.project==='zakupki')?.task;
      const supplierLabel=group.members.length>1
        ? select('Поставщик',group.members.map((m,i)=>[i,m.supplier]),group.members.indexOf(item))
        : el('small',{},item.supplier);
      if(group.members.length>1)supplierLabel.onchange=()=>inspect(group.members[Number(supplierLabel.value)]);
      team.setChats(chats);
      box.replaceChildren(el('h3',{},item.title),actions(link('Источник ↗',item.url),supplierLabel));
      const record=board.items.find(r=>r.profile===item.profile&&r.id===item.id);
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
        const placements=purchasePlacements(item,group,box);
        if(placements)box.append(placements);
        return;
      }
      const [r,meta]=await Promise.all([call('research_get',key(item)),call('feed_status')]);
      if(!here(box))return;
      config=meta;
      const toolbar=actions(button(r.phase==='queued'?'Поручить агенту':'Продолжить с агентом',()=>launch(r),'do'),
        brief.chats&&task?button('Чаты исследования',()=>brief.chats(task)):null);
      if(r.customer)box.append(el('p',{},r.customer));
      box.append(toolbar,details,team.discussion(r));
      if(r.max_sum)box.append(el('p',{},'Начальная цена '+money(r.max_sum)+(r.deadline?' · до '+local(at(r.deadline),true)+' МСК':'')));
      if(r.estimate)box.append(result(r),el('p',{},'Оферта '+cents(r.estimate.bid_kopecks)+' · Расходы '+cents(r.estimate.cost_kopecks)+' · Позиций '+r.estimate.priced+' из '+r.estimate.total));
      if(r.risks)box.append(el('h4',{class:'urgent'},'Риски'),el('p',{},r.risks));
      if(r.next_action)box.append(el('h4',{},'Следующий шаг'),el('p',{},r.next_action));
      const placements=purchasePlacements(item,group,box);
      if(placements)box.append(placements);
      box.append(phaseEditor(r,box));
      box.append(el('h4',{},'Журнал исследования'));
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
    }catch(e){if(here(box))msg(e.message);}
  }
  function installProcurementSettings(){
    const nav=$('#settings-nav');
    const settingsPane=el('section',{class:'settings-pane procurement-settings','data-section':'procurement',hidden:true});
    const tab=button('Закупки',()=>{if(settingsPane.hidden)load();},'ghost');
    tab.dataset.section='procurement';
    tab.prepend(icon('search'));
    nav.querySelector('[data-section="board"]').after(tab);
    nav.parentElement.append(settingsPane);
    const setting=(title,hint,control)=>el('label',{class:'setting'},
      el('span',{class:'text'},title,el('span',{},hint)),control);
    const heading=el('h3',{},'Закупки');
    let loading=false;
    async function load(){
      if(loading)return;
      loading=true;
      settingsPane.replaceChildren(heading,el('p',{role:'status'},'Загрузка…'));
      try{
        const initial=await call('feed_status');
        let revision=initial.revision;
        const interval=el('input',{class:'field',type:'number',min:0,max:1440,step:1,value:initial.minutes,required:true});
        const target=el('input',{class:'field',type:'number',min:0,max:1000,step:1,value:initial.target,required:true});
        const save=el('button',{type:'submit',class:'btn primary'},'Сохранить');
        const feedback=el('p',{role:'status'});
        const form=el('form',{},
          setting('Интервал обновления ленты, мин','5–1440 минут, пока приложение запущено. Укажите 0 для ручного обновления.',interval),
          button('Столбцы активных закупок',()=>table.edit()),
          el('details',{class:'feed-budget'},el('summary',{},'Расчёт прибыли в исследованиях'),
            setting('Плановая прибыль на 100 ₽ затрат, ₽','Например, при значении 20 на каждые 100 ₽ затрат закладываем 20 ₽ прибыли. Это влияет на бюджет оставшихся позиций.',target)),
          el('div',{class:'row'},feedback,save));
        target.oninvalid=()=>{target.closest('details').open=true;};
        form.onsubmit=async event=>{
          event.preventDefault();
          if(save.disabled)return;
          save.disabled=true;
          feedback.textContent='';
          feedback.classList.remove('error');
          try{
            const saved=await call('feed_configure',{minutes:interval.valueAsNumber,target:target.valueAsNumber,revision});
            revision=saved.revision;
            feedback.textContent='Настройки сохранены';
            reload(true);
          }catch(error){
            feedback.classList.add('error');
            feedback.textContent=error.message;
          }finally{save.disabled=false;}
        };
        settingsPane.replaceChildren(heading,form);
      }catch(error){
        settingsPane.replaceChildren(heading,el('p',{class:'error',role:'alert'},error.message),button('Повторить',load));
      }finally{
        loading=false;
      }
    }
  }
  const research=button('Закупка',async()=>{
    const id=state.task;
    const current=researchMap.byTask.get(id);
    if(current)return inspect(current);
    try{
      const {card}=await call('task_context',{task:id});
      if(card&&state.task===id)await inspect(card);
    }catch(e){toast(e.message);}
  });
  const edit=$('#edit-purchase');
  const chats=button('Чаты задачи',()=>brief.chats(state.task));
  edit.after(research,chats);
  function taskTools(){
    const r=researchMap.byTask.get(state.task);
    team.commentHint(r);
    research.hidden=edit.hidden||state.on!=='local';
    research.textContent=r?'Журнал · '+phases[r.phase]:'Открыть закупку';
    chats.hidden=!brief.chats||!state.task||state.on!=='local';
  }
  async function refreshLinks(){
    if(mode)return reload(true);
    const seq=++token;
    const board=await call('research_board');
    if(seq!==token)return;
    remember(board.items);
    if(state.board)renderColumns();
  }
  const team=installTeam({call,brief,catalog,dialog,body,open,msg,leaveBoard:leave,inspect,
    refresh:()=>refreshLinks().catch(e=>toast(e.message)),phases,boardTools});
  catalog.setPurchaseOpener(inspect);
  installProcurementSettings();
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
    if(source.from_feed&&!supplier.value)return promote(source,destination.research,destination);
    dropPurchase(source.from_feed?{...source,profile:supplier.value}:source,destination)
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
    all.replaceWith(headingRow,team.notesButton,labButton);
    if(focused===createBoard||focused===team.notesButton||focused===labButton){
      focused.focus({preventScroll:true});
    }
  };
  if(state.board)renderNav();
  taskTools();
  new MutationObserver(taskTools).observe(edit,{attributes:true,attributeFilter:['hidden']});
  if(globalThis.ZakazOpenResearch)show('kanban',true);
  else if(globalThis.ZakazOpenFeed ?? initial)show('kanban');
  else {team.returned();refreshLinks().catch(e=>toast(e.message));}
  return {leave,show};
}
