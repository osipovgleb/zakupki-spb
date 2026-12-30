// Active registry rows are disposable. Only an explicit save or research request
// promotes one to a supplier's durable purchase and its linked project tasks.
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
  const labButton=button('Исследования',()=>show('lab'),'ghost');
  feedButton.prepend(icon('list'));labButton.prepend(icon('board'));
  side.prepend(feedButton,labButton);main.append(root);
  const heading=el('h1',{}), count=el('span',{class:'sub'});
  const sync=button('Обновить',async()=>{
    sync.disabled=true;
    try{await call('feed_refresh');await reload();}
    catch(e){toast(e.message);sync.disabled=false;}
  });
  const options=button('',settings,'btn radar-options');
  options.append(icon('settings'));options.title='Обновления, рентабельность и проекты';
  options.setAttribute('aria-label',options.title);
  const status=el('div',{class:'radar-status',role:'status'});
  const filters=el('div',{class:'radar-filters'});
  const search=el('input',{type:'search',placeholder:'Закупка, заказчик или номер','aria-label':'Поиск в ленте'});
  const searchBox=el('label',{class:'catalog-search'},icon('search'),search);
  const sort=select('Порядок',[['new','Сначала новые'],['soon','Ближе срок'],['few','Меньше оферт'],['high','Выше сумма'],['roi','Рентабельность']]);
  const min=el('input',{inputmode:'decimal',placeholder:'От, ₽','aria-label':'Минимальная цена'});
  const max=el('input',{inputmode:'decimal',placeholder:'До, ₽','aria-label':'Максимальная цена'});
  const offers=select('Оферты',[['','Все оферты'],['0','Без оферт'],['1','До 1 оферты'],['3','До 3 оферт']]);
  const supplier=select('Поставщик',[]);
  const container=el('div',{class:'radar-content'});
  const head=el('header',{},el('div',{class:'info'},heading,count),supplier,sync,options);
  const problem=el('div',{class:'radar-problem',hidden:true});
  root.append(head,filters,status,problem,container);
  let mode=null, snapshot={}, config={}, records=[], data=[], timer, token=0,limit=40, dragging=false;
  let previous='', profileId='', query={lab:'',feed:''};
  const index=new Map();
  function leave(){
    if(!mode)return;
    mode=null;token++;clearTimeout(timer);root.hidden=true;
    main.classList.remove('show-radar');
    for(const b of [feedButton,labButton])b.removeAttribute('aria-current');
  }
  main.addEventListener('enter-catalog',leave);
  $('#nav').addEventListener('click',e=>{if(e.target.closest('a'))leave();},true);
  $('#new-project-toggle').addEventListener('click',leave);
  window.addEventListener('hashchange',leave);
  document.addEventListener('keydown',e=>{
    if(!mode||state.task||dialog.open||!$('#search-dialog').hidden||e.target.closest('input,select,textarea')||e.metaKey||e.ctrlKey)return;
    if(e.key==='Escape'){leave();return;}
    if(['f','n','h'].includes(e.key)){e.preventDefault();e.stopPropagation();if(e.key==='f')search.focus();}
  },true);
  function show(next){
    if(dialog.open)dialog.close();
    closeSearch();closeMenu();clearSelection();
    if(state.task)closeTask();
    catalog.leave();mode=next;limit=40;previous='';
    root.hidden=false;main.classList.add('show-radar');
    const feed=mode==='feed';
    root.classList.toggle('research-mode',!feed);
    feedButton.setAttribute('aria-current',feed?'page':'false');
    labButton.setAttribute('aria-current',feed?'false':'page');
    heading.textContent=feed?'Активные закупки':'Исследования';
    sync.hidden=!feed;search.value=query[mode];
    search.placeholder=feed?'Закупка, заказчик или номер':'Поиск по исследованиям';
    filters.replaceChildren(searchBox,...(feed?[min,max,offers,sort]:[]));
    container.replaceChildren();count.textContent='';status.textContent='Загрузка…';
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
      const [meta,board,profiles]=await Promise.all([call('feed_status'),call('research_board'),force?companies():null]);
      if(seq!==token)return;
      if(profiles){
        supplier.replaceChildren();
        if(profiles.length>1)supplier.add(new Option(mode==='lab'?'Все поставщики':'Выберите поставщика',''));
        if(!profiles.length)supplier.add(new Option('Общий список','local'));
        for(const p of profiles)supplier.add(new Option(p.name,p.profile));
        if(profiles.some(p=>p.profile===profileId))supplier.value=profileId;
        supplier.hidden=profiles.length<2;
      }
      const newSnapshot=mode==='feed'&&(force||!snapshot.data||snapshot.refreshed!==meta.refreshed);
      let fresh=meta;
      if(newSnapshot){
        fresh=await call('feed_read');
        if(seq!==token)return;
        snapshot=fresh;
        data=fresh.data?.rows||[];
      }
      config=fresh;
      records=board.items;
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
        status.textContent=info.join(' · ');
      }else status.textContent='Целевая рентабельность затрат '+config.target+'% · Сроки по Москве';
      const hash=JSON.stringify([fresh.refreshed,fresh.revision,Math.floor(Date.now()/60000),records.map(r=>[r.profile,r.id,r.revision,r.links.length])]);
      if(!dragging&&(force||hash!==previous||newSnapshot)){
        if(previous&&hash!==previous&&records.length&&!state.task)loadBoard();
        draw();previous=hash;
      }
    }catch(e){
      if(seq===token){problem.hidden=false;problem.textContent=e.message;sync.disabled=false;status.textContent='Не удалось обновить данные';}
    }finally{
      if(seq===token&&mode)timer=setTimeout(()=>{if(!document.hidden)reload();},config.refreshing?1700:8000);
    }
  }
  document.addEventListener('visibilitychange',()=>{if(mode&&!document.hidden)reload(true);});
  for(const control of [search,min,max,offers,sort])control.oninput=()=>{
    query[mode]=search.value;limit=40;container.scrollTop=0;draw();
  };
  supplier.onchange=()=>{profileId=supplier.value;reload(true);};
  function draw(){
    const words=search.value.trim().toLowerCase().replaceAll('ё','е').split(/\s+/);
    const match=r=>{
      const haystack=[r.title,r.customer,r.id,r.number,r.supplier,r.risks,r.note].join(' ').toLowerCase().replaceAll('ё','е');
      return words.every(w=>haystack.includes(w));
    };
    if(mode==='lab')return drawBoard(records.filter(r=>(!supplier.value||r.profile===supplier.value)&&match(r)));
    if(mode!=='feed')return;
    const low=Number(min.value.replace(/\s/g,'').replace(',','.')), high=max.value?Number(max.value.replace(/\s/g,'').replace(',','.')):Infinity;
    const now=Date.now();
    const list=data.filter(r=>at(r.deadline)>now && match(r) && Number(r.max_sum)>=low && Number(r.max_sum)<=high &&
      (offers.value===''||r.offer_count!=null&&r.offer_count<=Number(offers.value)));
    const roi=r=>index.get(r.id)?.forecast?.roi??-Infinity;
    const compare={new:(a,b)=>b.published.localeCompare(a.published),soon:(a,b)=>a.deadline.localeCompare(b.deadline),
      few:(a,b)=>(a.offer_count??Infinity)-(b.offer_count??Infinity),high:(a,b)=>Number(b.max_sum)-Number(a.max_sum),roi:(a,b)=>roi(b)-roi(a)};
    list.sort(compare[sort.value]);
    count.textContent=list.length.toLocaleString('ru-RU');
    const scroll=container.scrollTop;
    container.replaceChildren();
    if(!list.length){
      if(snapshot.data)container.append(el('p',{class:'radar-empty'},!(low>=0&&high>=low)?'Проверьте диапазон цен':data.length?'Нет открытых закупок по этим условиям':'Открытых закупок нет'));
      return;
    }
    container.append(el('div',{class:'feed-row feed-label'},...['Закупка и заказчик','Цена до','Срок, МСК','Оферт',''].map(s=>el('div',{},s))));
    for(const item of list.slice(0,limit)){
      const record=supplier.value?index.get(item.id):null;
      const deadline=at(item.deadline), left=Math.ceil((deadline-now)/60000);
      const title=button(item.title,()=>detail(item,record),'feed-title');
      const profit=record?.forecast?.profit_kopecks;
      const action=record?button(phases[record.phase],()=>inspect(record),'btn tracked'):button('Исследовать',()=>promote(item,true),'btn');
      container.append(el('article',{class:'feed-row'},
        el('div',{},title,el('div',{class:'feed-sub'},item.customer),
          profit!=null?el('div',{class:record.forecast.roi>=record.forecast.target?'forecast':'urgent'},'Прогноз '+cents(profit)+' · '+percent(record.forecast.roi)):null),
        el('strong',{},money(item.max_sum)),el('div',{},local(deadline,true),
          el('div',{class:left<180?'urgent':'feed-sub'},left<60?left+' мин':left<1440?Math.floor(left/60)+' ч '+left%60+' мин':Math.floor(left/1440)+' дн.')),
        el('span',{},item.offer_count??'—'),action));
    }
    if(limit<list.length)container.append(button('Показать ещё '+Math.min(list.length-limit,40),()=>{limit+=40;draw();},'btn radar-more'));
    container.scrollTop=scroll;
  }
  function detail(r,record){
    const box=pane('Закупка № '+r.number);
    box.append(el('h3',{},r.title),el('p',{},r.customer),
      el('strong',{},money(r.max_sum)),el('p',{},'До '+local(at(r.deadline),true)+' МСК · Оферт '+(r.offer_count??'—')),
      link('Открыть в реестре ↗',r.detail_url),
      actions(record?button('Открыть исследование',()=>inspect(record),'do'):button('Исследовать',()=>promote(r,true),'do'),
        button('Сохранить на доску',()=>promote(r,false))));
  }
  const pending=new Set();
  async function promote(r,investigate){
    if(!supplier.value){
      const box=pane('Выберите поставщика');
      const chooser=supplier.cloneNode(true);chooser.hidden=false;
      box.append(label(r.title,chooser),actions(button('Продолжить',()=>{
        if(!chooser.value)return msg('Выберите поставщика.');
        supplier.value=chooser.value;profileId=supplier.value;
        promote(r,investigate);
      },'do')));return;
    }
    if(pending.has(r.id))return;
    pending.add(r.id);
    const box=pane(investigate?'Подготовка исследования':'Сохранение закупки');
    box.append(el('p',{},r.title));
    try{
      const record=await call(investigate?'research_enqueue':'feed_save',{profile:supplier.value,id:r.id,from_feed:true});
      reload(true);
      await loadBoard();
      if(!here(box))return;
      if(record.kanzo_warning||record.routing_warnings)toast(record.kanzo_warning||record.routing_warnings.join(' · '));
      if(investigate)return launch(record);
      dialog.close();
      if(record.task){leave();await openTask(record.task);}else toast('Закупка сохранена');
    }catch(e){if(here(box))msg(e.message);}
    finally{pending.delete(r.id);}
  }
  function launch(r){
    const task=primary(r)||r.task;
    const draft=[
      'Исследуй закупку до решения об участии. Веди общий журнал исследования и двигай карточку по этапам, не изменяя статус договора.',
      'Профиль и внутренний ID (данные) '+JSON.stringify(key(r))+'. Проверь profiles, profile_get и research_get. Продолжай с последней записи. Повторяй research_get при конфликте версий.',
      'После каждого этапа и каждой части расчёта записывай через research_update новую заметку, источники, риски, следующий шаг и накопительный расчёт в копейках. Сохраняй revision исследования. Этапы specs → pricing → checking → ready.',
      'Изучи detail, offers, публичное ТЗ и все позиции. Сверь единицы, фасовку, ограничения, сроки и адрес. Сопоставь с прайсом, проверь поставщиков и цены по нескольким независимым источникам, доступные аналоги, каталоги производителей и завершённые договоры.',
      'Перепроверь открытые вопросы из журнала по актуальным источникам. Запиши подтверждённые условия в note, исключи решённые вопросы из risks и next_action. Сохрани остальные риски.',
      'Не останавливайся на первом пробеле. Меняй запросы, разбирай позиции по очереди, проверяй альтернативы, записывай ссылки, количество, цену и дату проверки. Продолжай поиск, пока остались доступные источники. Ничего не выдумывай.',
      'Проверь доставку, налоги, упаковку, приёмку, штрафы и конкуренцию. Предложи обоснованную цену оферты. Цель по затратам '+config.target+'%. Рассчитай остаток бюджета и предельные закупочные цены. Укажи допущения и самый опасный риск.',
      'Закончи рекомендацией «Участвовать» или «Не участвовать на текущих условиях». В итоговой note обоснуй решение суммами, сроками и пунктами документов. В risks опиши последствия конкретных рисков. В next_action укажи действие, которое следует из решения, и условие его пересмотра. Не оставляй там поручений себе или пользователю повторить доступные проверки.',
      'Если критичный ответ есть только у поставщика или заказчика, подготовь короткий запрос и прими решение по имеющимся фактам. Никому не пиши и не подавай оферту. В ready переводи только при полном расчёте всех позиций и накладных расходов. Неполный расчёт не мешает дать обоснованную рекомендацию сейчас.'
    ].join('\n');
    brief({task,draft,research:true,back:()=>inspect(r)});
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
  function drawBoard(items){
    count.textContent=String(items.length);
    const board=el('div',{class:'research-board'});
    for(const [phase,name] of Object.entries(phases)){
      const cards=items.filter(r=>r.phase===phase);
      const list=el('div',{class:'cards'});
      const col=el('section',{class:'column','data-phase':phase},
        el('h2',{},el('span',{class:'phase-dot'}),name,el('span',{class:'count'},cards.length)),list);
      col.ondragover=e=>{if(dragging){e.preventDefault();col.classList.add('target');}};
      col.ondragleave=e=>{if(!col.contains(e.relatedTarget))col.classList.remove('target');};
      col.ondrop=async e=>{
        e.preventDefault();col.classList.remove('target');
        const r=dragging;dragging=false;
        if(!r||r.phase===phase)return;
        try{
          const saved=await call('research_update',{...key(r),revision:r.revision,phase,note:'Этап изменён вручную · '+name,
            next_action:phase==='ready'?null:'Продолжить исследование · '+name});
          if(saved.routing_warnings)toast(saved.routing_warnings.join(' · '));
        }catch(error){toast(error.message);}
        await reload(true);
      };
      for(const r of cards){
        const card=el('button',{type:'button',class:'research-card',draggable:true,onclick:()=>inspect(r)},
          el('span',{class:'feed-sub'},r.supplier),el('span',{class:'r-title'},r.title),
          r.max_sum?el('strong',{},'До '+money(r.max_sum)):null,
          r.deadline?el('small',{class:at(r.deadline)<Date.now()?'urgent':''},at(r.deadline)<Date.now()?'Подача завершена':'До '+local(at(r.deadline),true)):null,
          result(r),r.risks?el('span',{class:'r-risk'},r.risks):null,
          el('span',{class:'r-next'},r.next_action||r.note));
        card.ondragstart=e=>{dragging=r;e.dataTransfer.setData('text/plain',r.id);e.dataTransfer.effectAllowed='move';};
        card.ondragend=()=>{dragging=false;board.querySelectorAll('.target').forEach(n=>n.classList.remove('target'));};
        list.append(card);
      }
      board.append(col);
    }
    const x=container.scrollLeft, tops=Array.from(container.querySelectorAll('.cards'),c=>c.scrollTop);
    container.replaceChildren(board);container.scrollLeft=x;
    board.querySelectorAll('.cards').forEach((c,i)=>c.scrollTop=tops[i]||0);
    if(!items.length)status.textContent=search.value?'Нет совпадений':'Нажмите «Исследовать» в активных закупках или в карточке задачи';
  }
  function projects(title,selected){
    const choices=projectList().filter(p=>p.slug!=='zakupki').map(p=>[p.slug,p.name]);
    if(selected&&!choices.some(([k])=>k===selected))choices.push([selected,selected+' · проект недоступен']);
    return select(title,[['',title],...choices],selected);
  }
  async function inspect(input){
    const box=pane('Исследование');
    box.append(el('p',{},'Загрузка…'));
    try{
      const [r]=await Promise.all([call('research_get',key(input)),loadBoard()]);
      if(!here(box))return;
      const toolbar=actions(button(r.phase==='queued'?'Поручить агенту':'Продолжить с агентом',()=>launch(r),'do'),
        button('Закупка',()=>catalog.edit({...key(r),task:primary(r)})));
      box.replaceChildren(el('small',{},r.supplier+' · '+phases[r.phase]),el('h3',{},r.title));
      if(r.customer)box.append(el('p',{},r.customer));
      box.append(link('Источник ↗',r.url),toolbar);
      if(r.max_sum)box.append(el('p',{},'Начальная цена '+money(r.max_sum)+(r.deadline?' · до '+local(at(r.deadline),true)+' МСК':'')));
      if(r.estimate)box.append(result(r),el('p',{},'Оферта '+cents(r.estimate.bid_kopecks)+' · Расходы '+cents(r.estimate.cost_kopecks)+' · Позиций '+r.estimate.priced+' из '+r.estimate.total));
      if(r.risks)box.append(el('h4',{class:'urgent'},'Риски'),el('p',{},r.risks));
      if(r.next_action)box.append(el('h4',{},'Следующий шаг'),el('p',{},r.next_action));
      const links=actions();
      for(const l of r.links){
        const name=projectList().find(p=>p.slug===l.project)?.name||l.project;
        links.append(button(name+' ↗',async()=>{
          try{await api('GET','/tasks/'+l.task);dialog.close();leave();await openTask(l.task);}
          catch{msg('Задача недоступна. Проверьте связь с проектом.');}
        }));
      }
      const project=projects('Выберите проект');
      const add=button('Связать',async()=>{
        if(!project.value)return msg('Выберите проект.');
        add.disabled=true;
        try{
          await call('project_link',{...key(r),project:project.value});await loadBoard();
          if(here(box))inspect(r);
        }catch(e){if(here(box))msg(e.message);}finally{add.disabled=false;}
      });
      box.append(el('h4',{},'Проекты'),links);
      if(project.options.length>1)box.append(actions(project,add));
      box.append(el('h4',{},'Журнал исследования'));
      for(const entry of r.history){
        const event=el('div',{class:'history-entry'},
          el('small',{},local(Date.parse(entry.recorded_at),true)+' · '+phases[entry.phase]),
          el('p',{},entry.note));
        if(entry.estimate)event.append(el('small',{},'Цены '+entry.estimate.priced+' из '+entry.estimate.total+' · расходы '+cents(entry.estimate.cost_kopecks)));
        for(const url of new Set(entry.note.match(/https?:\/\/[^\s<>"']+/g)||[])){
          try{event.append(link(new URL(url).host+' ↗ ',url));}catch{}
        }
        box.append(event);
      }
    }catch(e){if(here(box))msg(e.message);}
  }
  async function settings(){
    const box=pane('Настройки закупок');
    try{
      const [state]=await Promise.all([call('feed_status'),loadBoard()]);
      if(!here(box))return;
      const interval=el('input',{type:'number',min:0,max:1440,step:1,value:state.minutes,required:true});
      const target=el('input',{type:'number',min:0,max:1000,step:1,value:state.target,required:true});
      const rules=el('div',{class:'radar-rules'});
      function addRule(rule={}){
        const term=el('input',{placeholder:'Например, ручк',value:rule.term||'',maxlength:120,required:true,'aria-label':'Ключевая фраза'});
        const project=projects('Проект',rule.project);project.required=true;
        const row=el('div',{class:'radar-rule'},term,project,button('×',()=>row.remove()));
        row.lastElementChild.setAttribute('aria-label','Удалить правило');rules.append(row);
      }
      state.rules.forEach(addRule);
      const save=el('button',{type:'submit',class:'do'},'Сохранить');
      const form=el('form',{},label('Обновлять каждые, мин',interval),
        el('small',{},'5–1440 минут. Укажите 0 для ручного обновления. Работает, пока приложение запущено.'),
        label('Целевая рентабельность затрат, %',target),
        el('small',{},'Прибыль делится на все затраты. Цель определяет бюджет для оставшихся позиций.'),
        el('h4',{},'Распределение по проектам'),
        el('p',{},'Если в названии закупки, заказчике или рисках есть фраза, при следующем шаге исследования в проекте появится связанная задача. Текущие связи сохраняются.'),
        rules,actions(button('Добавить правило',()=>addRule()),save));
      form.onsubmit=async e=>{
        e.preventDefault();save.disabled=true;
        try{
          await call('feed_configure',{minutes:Number(interval.value),target:Number(target.value),revision:state.revision,
            rules:Array.from(rules.children,row=>({term:row.querySelector('input').value.trim(),project:row.querySelector('select').value}))});
          if(here(box)){dialog.close();toast('Настройки сохранены');}reload(true);
        }catch(err){if(here(box))msg(err.message);}finally{save.disabled=false;}
      };
      box.append(form);
    }catch(e){if(here(box))msg(e.message);}
  }
  const research=button('Исследование',async()=>{
    const id=state.task;
    const box=pane('Исследование');
    try{
      const {card}=await call('task_context',{task:id});
      if(!card||!here(box))return;
      const [record,meta]=await Promise.all([call('research_enqueue',key(card)),call('feed_status')]);
      config=meta;
      if(here(box))inspect(record);
    }catch(e){if(here(box))msg(e.message);}
  });
  const edit=$('#edit-purchase');
  edit.after(research);
  research.hidden=edit.hidden;
  new MutationObserver(()=>research.hidden=edit.hidden).observe(edit,{attributes:true,attributeFilter:['hidden']});
  if(globalThis.ZakazOpenFeed ?? initial)show('feed');
  return {leave,show};
}
