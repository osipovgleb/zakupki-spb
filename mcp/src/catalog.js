'use strict';
// Extend Kanzo's own navigation, command search and task drawer. Loaded after app.js.
function installCatalog({call, dialog, body, open, msg, updateLink}) {
  const sections = {purchases:'Закупки',contracts:'Документы',suppliers:'Поставщики',prices:'Прайсы'};
  const stages = {inbox:'Входящие',review:'Оценка',bid:'Участвуем',submitted:'Оферта подана',won:'Выиграли',executing:'Исполнение',completed:'Выполнено',skipped:'Пропускаем',lost:'Не выиграли'};
  const prompts = {purchases:'Название, номер или решение',contracts:'Договор, файл или результат',suppliers:'Название или предпочтения',prices:'Товар или артикул'};
  const empty = {purchases:'Закупок пока нет',contracts:'Документов пока нет',suppliers:'Поставщиков пока нет',prices:'Позиции прайса можно добавить через Codex'};
  const paths = {
    purchases:'M5 5h14l2 15H3L5 5zm4 4V5a3 3 0 0 1 6 0v4',
    contracts:'M5 3h9l5 5v13H5z M14 3v6h5 M9 13h6 M9 17h4',
    suppliers:'M3 21V5l11-2v18M14 9h7v12H3M7 9h3M7 13h3M7 17h3M17 13h1M17 17h1',
    prices:'M3 4h9l9 9-8 8-10-10z M7 8a1 1 0 1 0 2 0 1 1 0 1 0-2 0'
  };
  const art = kind => {
    const span=el('span',{class:'icon'});
    span.innerHTML='<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="'+paths[kind]+'"/></svg>';
    return span;
  };
  const btn=(label,onclick,cls='btn')=>el('button',{type:'button',class:cls,onclick},label);
  const docs=globalThis.ZakazDocuments;
  const money=n=>n==null ? '' : (n/100).toLocaleString('ru-RU',{style:'currency',currency:'RUB'});
  const date=s=>s ? globalThis.ZakazLocale.fullTime(s) : '';
  const keyOf=row=>({profile:row.profile,id:row.id});
  const warning=e=>msg(e.message || String(e));
  const safeLink=(text,url)=>{
    if(!url || !/^https?:\/\//i.test(url))return null;
    return el('a',{href:url,target:'_blank',rel:'noopener noreferrer'},text);
  };
  const side=el('div',{id:'entities',role:'navigation','aria-label':'Разделы приложения'});
  const sideButtons={};
  for (const [kind,label] of Object.entries(sections)){
    const b=btn(label,()=>browse(kind),'ghost');
    b.prepend(art(kind)); b.title=label; b.dataset.kind=kind;
    side.append(b);sideButtons[kind]=b;
  }
  $('#new-project-toggle').before(side);
  const main=$('main');
  const catalog=el('section',{id:'catalog',hidden:true});
  const title=el('h1',{});
  const filter=el('input',{class:'field',type:'search',maxlength:200,autocomplete:'off'});
  const who=el('select',{class:'field','aria-label':'Поставщик'});
  const create=btn('',()=>add(active),'btn primary');
  const rows=el('div',{class:'results','aria-live':'polite'});
  const tools=el('div',{class:'catalog-tools'},el('label',{class:'catalog-search'},icon('search'),filter),who);
  catalog.append(el('header',{},el('div',{class:'info'},title),create),tools,rows);
  main.append(catalog);
  let active=null, listing=0, debounce, profilesRequest=0, openPurchase;
  async function profiles(){
    const all=[];
    let offset=0;
    do {
      const page=await call('profiles',{offset});
      all.push(...page.items);
      offset=page.next_offset;
    }while(offset!=null);
    return all;
  }
  async function fillSuppliers(id){
    const seq=++profilesRequest;
    who.replaceChildren(new Option('Все поставщики',''));
    const options=await profiles();
    if(seq!==profilesRequest)return;
    for(const p of options)who.add(new Option(p.name,p.profile));
    who.value=options.some(p=>p.profile===id)?id:'';
    who.hidden=active==='suppliers'||!options.length;
  }
  function leave(){
    active=null;listing++;profilesRequest++;
    clearTimeout(debounce);
    catalog.hidden=true;
    main.classList.remove('show-catalog');
    document.documentElement.classList.remove('in-catalog');
    for(const b of Object.values(sideButtons))b.removeAttribute('aria-current');
  }
  async function browse(kind,profile='',query=''){
    if(!Object.hasOwn(sections,kind))return;
    if(dialog.open)dialog.close();
    closeSearch();closeMenu();clearSelection();
    if(state.task)closeTask();
    active=kind;listing++;
    catalog.hidden=false;
    main.dispatchEvent(new Event('enter-catalog'));
    main.classList.add('show-catalog');
    document.documentElement.classList.add('in-catalog');
    for(const [k,b] of Object.entries(sideButtons))b.setAttribute('aria-current',k===kind?'page':'false');
    title.textContent=sections[kind];
    filter.placeholder=prompts[kind];filter.setAttribute('aria-label','Поиск · '+sections[kind]);filter.value=query;
    create.hidden=kind==='prices';
    create.replaceChildren(icon('plus'),kind==='suppliers'?'Поставщик':kind==='contracts'?'Загрузить документ':'Закупка');
    who.hidden=true;
    rows.replaceChildren(el('div',{class:'note'},'Загрузка…'));
    try {
      await fillSuppliers(profile);
      if(active===kind)await list();
    }catch(e){rows.replaceChildren(el('div',{class:'note'},e.message));}
  }
  $('#nav').addEventListener('click',e=>{if(e.target.closest('a'))leave();},true);
  $('#new-project-toggle').addEventListener('click',leave);
  window.addEventListener('hashchange',leave);
  document.addEventListener('keydown',e=>{
    if(dialog.open||!$('#settings-dialog').hidden)return;
    if((e.ctrlKey||e.metaKey)&&e.code==='KeyK'&&e.key!=='k'){
      e.preventDefault();e.stopPropagation();openSearch();return;
    }
    if(!active||state.task||!$('#search-dialog').hidden||e.target.closest('input,select,textarea'))return;
    if(e.key==='Escape' && !state.menu && !document.querySelector('.search-dialog:not([hidden])'))leave();
    if(!e.metaKey&&!e.ctrlKey&&['n','f','h'].includes(e.key)){
      e.stopPropagation();e.preventDefault();
      if(e.key==='n'&&!create.hidden)create.click();
      if(e.key==='f')filter.focus();
    }
  },true);
  function summaryFor(kind,item){
    const ref=item.id?[item.supplier,'№ '+item.id].filter(Boolean).join(' · '):'Без закупки';
    if(kind==='suppliers')return [item.supplier,item.preferences || 'Закупки, договоры и прайсы',''];
    if(kind==='prices')return [item.name,item.supplier+' · '+item.sku+' · '+item.as_of,money(item.unit_kopecks)+' / '+item.unit];
    if(kind==='contracts')return [item.filename||item.title,[item.filename&&item.title,ref,item.summary].filter(Boolean).join(' · '),docs.kinds[item.kind]||stages[item.stage]];
    if(item.supplier_count>1&&!who.value)return [item.title,'№ '+item.id+' · Поставщики: '+item.supplier_count,''];
    return [item.title,[ref,item.decision||item.summary].filter(Boolean).join(' · '),stages[item.stage]];
  }
  function resultRow(kind,item,onclick){
    const [name,detail,meta]=summaryFor(kind,item);
    return el('button',{class:'result local-result',type:'button',onclick,title:[name,detail].join('\n')},
      art(kind),el('span',{class:'body'},el('span',{class:'title'},name),el('span',{class:'entity-detail'},detail)),
      meta?el('span',{class:'meta'},meta):null);
  }
  async function list(offset=0){
    if(!active)return;
    const request=++listing,kind=active;
    try{
      const data=await call('workspace_search',{kind,profile:who.value||null,query:filter.value.trim(),offset,unique_purchases:true});
      if(request!==listing)return;
      const page=data[kind];
      if(!offset){rows.replaceChildren();rows.scrollTop=0;}
      rows.querySelector('.more-entities')?.remove();
      if(!page.items.length&&!offset){
        rows.append(el('div',{class:'note'},filter.value.trim()||who.value?'Совпадений нет':empty[kind]));
      }
      for(const item of page.items){
        const row=resultRow(kind,item,()=>activate(kind,item));
        rows.append(kind==='purchases'?draggablePurchase(row,keyOf(item)):row);
      }
      if(page.next_offset!=null)rows.append(btn('Показать ещё',()=>list(page.next_offset),'btn more-entities'));
    }catch(e){if(request===listing)rows.replaceChildren(el('div',{class:'note'},e.message));}
  }
  filter.oninput=()=>{listing++;clearTimeout(debounce);debounce=setTimeout(()=>list(),140);};
  filter.onkeydown=e=>{if(e.key==='Enter')rows.querySelector('.result')?.click();};
  who.onchange=()=>list();
  async function add(kind){
    if(kind==='suppliers')return supplier();
    if(kind==='contracts')return uploadDocument();
    return edit(null,who.value);
  }

  // Keep Kanzo's own keyboard handler, selection, highlighting and task opening.
  const search=$('#search'), found=$('#search-results'), searchDialog=$('#search-dialog');
  const normalPick=pick;
  const scopes={all:'Все',tasks:'Задачи',...sections};
  const tabs=el('div',{class:'entity-tabs',role:'group','aria-label':'Где искать'});
  let scope='all';
  const chooseScope=k=>{
    scope=k;
    for(const b of tabs.children)b.setAttribute('aria-pressed',String(b.dataset.scope===scope));
  };
  for(const [k,label] of Object.entries(scopes)){
    const tab=btn(label,()=>{chooseScope(k);search.focus();runSearch();},'ghost');
    tab.dataset.scope=k; tabs.append(tab);
  }
  found.before(tabs);chooseScope('all');
  search.placeholder='Поиск по задачам, закупкам, договорам и поставщикам';
  search.maxLength=200;
  for(const n of [search,searchDialog.firstElementChild,$('#search-open')])n.setAttribute('aria-label','Поиск по всем разделам');
  $('#search-open').title='Поиск по всем разделам (⌘K)';
  new MutationObserver(()=>{if(searchDialog.hidden){++searchRequest;chooseScope('all');}}).observe(searchDialog,{attributes:true,attributeFilter:['hidden']});
  search.addEventListener('input',()=>{searchRequest++;results=[];});
  pick=item=>{
    if(!item.entity){leave();return normalPick(item);}
    closeSearch();
    if(item.more)return browse(item.entity,'',item.query);
    activate(item.entity,item.row);
  };
  runSearch=async()=>{
    if(searchDialog.hidden)return;
    const request=++searchRequest,query=search.value.trim(),kind=scope;
    results=[];
    const [local,tasks]=await Promise.allSettled([
      kind==='tasks'?{}:call('workspace_search',{query,kind,unique_purchases:true}),
      kind==='all'||kind==='tasks'?api('GET','/search?q='+encodeURIComponent(query)):[]
    ]);
    if(request!==searchRequest||searchDialog.hidden)return;
    selected=0;found.replaceChildren();found.scrollTop=0;
    function append(item,row){
      const index=results.length;results.push(item);
      row.classList.toggle('selected',index===0);
      row.onmousemove=()=>select(index);
      row.onclick=()=>pick(item);
      found.append(row);
    }
    const label=s=>found.append(el('div',{class:'label'},s));
    const shownPurchaseTasks=new Set();
    for(const [group,name] of Object.entries(sections)){
      const page=local.value?.[group];
      if(!page?.items.length)continue;
      label(name);
      const limit=kind==='all'?4:30;
      for(const row of page.items.slice(0,limit)){
        append({entity:group,row},resultRow(group,row));
        if(group==='purchases')for(const id of row.linked_tasks??[row.task])shownPurchaseTasks.add(id);
      }
      if(page.items.length>limit||page.next_offset!=null){
        append({entity:group,more:true,query},btn('Все совпадения →',null,'result entity-more'));
      }
    }
    const taskResults=(tasks.value??[]).filter(task=>!shownPurchaseTasks.has(task.id));
    if(taskResults.length){
      label('Задачи');
      for(const task of taskResults){
        append(task,el('button',{type:'button',class:'result'},
          el('span',{class:'dot',style:'background:'+projectColor(task.project)}),
          el('span',{class:'body'},el('span',{class:'title'},task.title),...summary(task)),
          el('span',{class:'meta'},key(task),tr(task.status))));
      }
    }
    if(local.status==='rejected'||tasks.status==='rejected')found.append(el('div',{class:'note'},'Часть данных недоступна. Повторите поиск.'));
    else if(!results.length)found.append(el('div',{class:'note'},query?'Совпадений нет':'Пока нет записей'));
    if(query)highlight('search',found,wordsOf(query));
  };

  // Dialog contents are disposable. Late responses must never replace a newer card.
  function view(label){
    open(label);
    const pane=el('div',{class:'entity-pane'});
    body.append(pane);
    return pane;
  }
  const current=pane=>dialog.open&&pane.isConnected;
  const field=(caption,control)=>el('label',{},caption,control);
  const input=(name,value='',attrs={})=>el('input',{name,value,...attrs});
  const line=(...children)=>el('div',{class:'entity-line'},...children);
  const actions=(...children)=>el('div',{class:'entity-actions'},...children);
  function bindSave(pane,form,save){
    form.addEventListener('submit',async e=>{
      e.preventDefault();
      if(!form.reportValidity())return;
      const button=form.querySelector('[type=submit]');
      if(button.disabled)return;
      button.disabled=true; msg('');
      try {await save(Object.fromEntries(new FormData(form)));}
      catch(error){if(current(pane))warning(error);}
      finally{button.disabled=false;}
    });
  }
  function submit(label){return el('button',{type:'submit',class:'do'},label);}
  function focus(control){if(control.isConnected){control.focus();control.select?.();}}
  async function supplier(profile=null){
    const pane=view(profile?'Поставщик':'Новый поставщик');
    try {
      const p=profile?await call('profile_get',{profile}):{revision:0};
      if(!current(pane))return;
      const name=input('name',p.name,{required:true,maxlength:160,placeholder:'Название компании'});
      const form=el('form',{},field('Название',name),
        field('Предпочтения',el('textarea',{name:'preferences',rows:4,maxlength:8192,placeholder:'Что поставляете, куда доставляете, какие условия важны'},p.preferences||'')),
        actions(submit('Сохранить')));
      pane.append(form);
      if(profile)pane.append(actions(...['purchases','contracts','prices'].map(k=>btn(sections[k],()=>browse(k,profile)))));
      bindSave(pane,form,async data=>{
        const saved=await call('supplier_save',{...data,profile,revision:p.revision});
        if(!current(pane))return;
        dialog.close();toast('Поставщик сохранён');
        if(active){await fillSuppliers(active==='suppliers'?'':saved.profile);await list();}
        updateLink().catch(()=>{});
      });
      focus(name);
    }catch(error){if(current(pane))warning(error);}
  }
  function amount(n){
    return n==null?'':Math.floor(n/100)+','+String(n%100).padStart(2,'0');
  }
  async function edit(record=null,preferred='',draft={},afterSave=null){
    const pane=view(record?'Закупка':'Новая закупка');
    try{
      const [history,suppliers]=await Promise.all([
        record?call('card_history',keyOf(record)):null,profiles()
      ]);
      if(!current(pane))return;
      const card=history?.items[0]||{revision:0,stage:'inbox',title:draft.title,url:draft.detail_url};
      if(record&&!card.id)throw new Error('Закупка не найдена');
      const result=card.result||{};
      const company=el('select',{name:'profile',required:true});
      if(!suppliers.length)company.add(new Option('Общий список','local'));
      if(!record&&suppliers.length>1&&!preferred)company.add(new Option('Выберите поставщика',''));
      for(const p of suppliers)company.add(new Option(p.name,p.profile));
      if(card.profile||preferred)company.value=card.profile||preferred;
      company.disabled=!!record;
      const stage=el('select',{name:'stage'});
      for(const [key,label] of Object.entries(stages))stage.add(new Option(label,key));
      stage.value=card.stage;
      const url=input('url',card.url,{type:'url',required:true,placeholder:'Ссылка из реестра или другой источник'});
      const id=input('id',card.id,{maxlength:80,readonly:!!record,placeholder:'Номер или короткий код'});
      const idField=field('Идентификатор закупки',id);
      const autoId=()=>{
        const fromRegistry=/\/procedure\/form\/view\/([A-Za-z0-9_.-]+)(?:[/?#]|$)/.test(url.value);
        idField.hidden=!record&&(!url.value||fromRegistry);
        if(!record&&fromRegistry)id.value='';
        id.required=!idField.hidden;
      };
      url.oninput=autoId;autoId();
      const outcome=el('details',{open:!!card.result||card.stage==='completed'},
        el('summary',{},'Результат договора'),
        field('Что выполнено',el('textarea',{name:'summary',rows:2,maxlength:4000},result.summary||'')),
        field('Ссылка на акт или отчёт',input('evidence_url',result.evidence_url,{type:'url'})),
        line(field('Выручка, ₽',input('revenue',amount(result.revenue_kopecks),{inputmode:'decimal'})),
             field('Затраты, ₽',input('cost',amount(result.cost_kopecks),{inputmode:'decimal'}))));
      stage.onchange=()=>{if(stage.value==='completed')outcome.open=true;};
      const form=el('form',{},
        field('Название',input('title',card.title,{required:true,maxlength:500,placeholder:'Что закупают'})),
        field('Ссылка на закупку',url),idField,
        line(suppliers.length?field('Поставщик',company):null,field('Статус',stage)),
        field('Решение',el('textarea',{name:'decision',rows:2,placeholder:'Условия, риски и обоснование'},card.decision||'')),
        field('Ссылка на решение',input('decision_url',card.decision_url,{type:'url'})),outcome,
        actions(submit(record?'Сохранить':afterSave?'Добавить закупку':'Сохранить закупку'),record?btn('Документы',()=>files(record)):null));
      pane.append(form);
      if(history){
        pane.append(el('details',{},el('summary',{},'История изменений'),
          ...history.items.map(v=>el('div',{class:'history-entry'},
            el('small',{},date(v.recorded_at)+' · '+stages[v.stage]),el('div',{},v.title),
            v.decision?el('p',{},v.decision):null,v.result?.summary?el('p',{},v.result.summary):null,
            el('div',{},[v.result?.revenue_kopecks!=null?'Выручка '+money(v.result.revenue_kopecks):'',v.result?.cost_kopecks!=null?'Затраты '+money(v.result.cost_kopecks):''].filter(Boolean).join(' · ')),
            actions(safeLink('Источник',v.url),safeLink('Решение',v.decision_url),safeLink('Акт',v.result?.evidence_url))))));
        if(!record.task)pane.append(btn('Найти или создать задачу',()=>publish(record)));
      }
      bindSave(pane,form,async data=>{
        const saved=await call('purchase_save',{...data,profile:company.value,revision:card.revision});
        if(!current(pane))return;
        if(afterSave){
          const retry=btn('Продолжить',async()=>{
            retry.disabled=true;
            try{await afterSave(saved);}
            catch(error){if(current(pane))warning(error);}
            finally{retry.disabled=false;}
          },'do');
          form.replaceChildren(el('p',{},'Закупка сохранена.'),retry);
          retry.disabled=true;
          try{await afterSave(saved);}finally{retry.disabled=false;}
          return;
        }
        if(saved.kanzo_warning){
          msg('Закупка сохранена. Связать её с задачей пока не удалось.');
          form.replaceChildren(btn('Повторить привязку',()=>publish(saved)));return;
        }
        dialog.close();toast('Закупка сохранена');
        await loadBoard();await list();
        if(!record&&saved.task)await openTask(saved.task);
        if(state.task)await updateLink();
      });
      if(!record)focus(form.elements.namedItem('title'));
    }catch(error){if(current(pane))warning(error);}
  }
  async function publish(item){
    try{
      const link=await call('kanzo_publish',keyOf(item));
      dialog.close();await loadBoard();await list();await openTask(link.task);
    }catch(error){warning(error);}
  }
  async function choosePurchase({title,onSelect,profile=who.value}={}){
    const pane=view(title);
    const searchBox=input('q','',{type:'search',placeholder:'Найти закупку',maxlength:200});
    const listBox=el('div',{class:'results'});
    pane.append(searchBox,listBox);
    let request=0,timer,choosing=false;
    async function selectRow(row){
      if(choosing)return;
      choosing=true;
      try{await onSelect(row);}
      catch(error){if(current(pane))warning(error);}
      finally{choosing=false;}
    }
    async function show(offset){
      const n=++request;
      try{
        const res=await call('workspace_search',{kind:'purchases',profile:profile||null,query:searchBox.value,offset,unique_purchases:false});
        if(request!==n||!current(pane))return;
        const page=res.purchases;
        if(!offset)listBox.replaceChildren();
        listBox.querySelector('.more-entities')?.remove();
        for(const row of page.items)listBox.append(resultRow('purchases',row,()=>selectRow(row)));
        if(page.next_offset!=null)listBox.append(btn('Ещё',()=>show(page.next_offset),'btn more-entities'));
        if(!page.items.length&&!offset)listBox.append(el('p',{},'Нет подходящих закупок'));
      }catch(error){if(current(pane))warning(error);}
    }
    searchBox.oninput=()=>{request++;clearTimeout(timer);timer=setTimeout(()=>show(0),140);};
    focus(searchBox);await show(0);
  }

  function documentForm(item={}, label='Загрузить'){
    const type=el('select',{name:'kind'});
    for(const [key,name] of Object.entries(docs.kinds))type.add(new Option(name,key));
    type.value=item.id?'contract':'other';
    return el('form',{'data-doc-upload':'','data-profile':item.profile,'data-purchase':item.id},
      field('Тип документа',type),field('Файл до 1 ГиБ',input('file','',{type:'file',required:true})),
      actions(submit(label)),el('p',{'data-upload-status':'',role:'status'}));
  }

  function uploadDocument(){
    const pane=view('Загрузить документ');
    const form=documentForm();
    pane.append(form);
    docs.bind(form,async saved=>{
      if(current(pane))await documentDetails(saved);
      await list();
    });
  }

  async function documentDetails(item){
    const pane=view('Документ');
    const download=el('a',{href:docs.fileUrl(item),download:item.filename},item.filename);
    const label=[docs.kinds[item.kind],item.size_bytes&&docs.size(item.size_bytes)].filter(Boolean).join(' · ');
    pane.append(el('h3',{},item.filename),el('p',{},label),download);
    const bind=btn(item.id?'Изменить связь':'Привязать к закупке',()=>choosePurchase({
      title:'К какой закупке привязать документ?',
      profile:'',
      onSelect:purchase=>change(keyOf(purchase),purchase.title)
    }));
    const unlink=btn('Убрать связь',()=>change({profile:null,id:null},null));
    const controls=actions(bind,item.id?unlink:null);
    if(item.id&&openPurchase)controls.prepend(btn('Открыть закупку',()=>openPurchase(item)));
    pane.append(el('p',{},item.id?(item.title||'Закупка № '+item.id):'Без закупки'),controls);
    let saving=false;
    async function change(key,title){
      if(saving)return;
      const origin=body.firstElementChild;
      saving=true;bind.disabled=unlink.disabled=true;
      try{
        const saved=await call('document_link',{document:item.document,revision:item.revision,...key});
        if(current(origin))documentDetails({...item,...saved,title});
        await list();
        if(state.task)await updateLink();
      }catch(error){if(current(origin))warning(error);}
      finally{saving=false;bind.disabled=unlink.disabled=false;}
    }
  }

  async function files(item){
    const pane=view('Договоры и документы');
    const listBox=el('ul',{class:'document-list'});
    const form=documentForm(item,'Прикрепить');
    const more=btn('Ещё документы',()=>load(more.dataset.offset));more.hidden=true;
    const headline=el('strong',{},item.title||'');
    const links=actions(btn('Решение и результат',()=>edit(item)));
    if(openPurchase)links.append(btn('Закупка',()=>openPurchase(item)));
    pane.append(headline,links,listBox,more,form);
    let all=[];
    async function load(offset=0){
      try {
        const page=await call('documents',{...keyOf(item),offset:Number(offset)});
        if(!current(pane))return;
        if(!offset)all=[];
        all.push(...page.items);
        docs.renderList(listBox,all);
        if(item.document){
          const idx=all.findIndex(f=>f.document===item.document);
          if(idx>=0)listBox.children[idx].classList.add('chosen-file');
          else if(!offset){
            const link=el('a',{href:docs.fileUrl(item),download:item.filename},item.filename);
            listBox.prepend(el('li',{class:'chosen-file'},link));
          }
        }
        if(!all.length)listBox.append(el('li',{},'Документов пока нет'));
        more.hidden=page.next_offset==null;
        more.dataset.offset=page.next_offset;
      }catch(error){if(current(pane))warning(error);}
    }
    docs.bind(form,async()=>{await load();await list();if(state.task)await updateLink();});
    await load();
  }
  async function activate(kind,item){
    if(kind==='suppliers')return supplier(item.profile);
    if(kind==='contracts')return item.document?documentDetails(item):files(item);
    if(kind==='prices'){
      const pane=view('Позиция прайса');
      pane.append(el('strong',{},item.name),el('p',{},item.supplier+' · '+item.sku),
        el('h3',{},money(item.unit_kopecks)+' / '+item.unit),el('p',{},'Цена на '+item.as_of),
        actions(btn('Поставщик',()=>supplier(item.profile)),btn('Весь прайс',()=>browse('prices',item.profile))));
      return;
    }
    return openPurchase?openPurchase(item):edit(item);
  }
  dialog.addEventListener('mousedown',e=>e.stopPropagation());
  // Consume old bookmarks once. Kanzo owns the project/task hash.
  const params=new URLSearchParams(location.search);
  const section=params.get('section');
  if(section){
    const profile=params.get('profile')||'',id=params.get('id')||'';
    history.replaceState(null,'','/'+location.hash);
    if(section==='edit')edit(profile&&id?{profile,id}:null,profile);
    else if(section==='profile')supplier();
    else if(section==='contracts'&&profile&&id)files({profile,id});
    else if(Object.hasOwn(sections,section))browse(section,profile);
  }
  return {browse,leave,edit,files,list,choosePurchase,setPurchaseOpener:handler=>{openPurchase=handler;}};
}
