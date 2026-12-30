'use strict';
// Extend Kanzo's own navigation, command search and task drawer. Loaded after app.js.
Object.assign(ICONS,{
  'catalog-purchases':'<path d="M5 5h14l2 15H3L5 5zm4 4V5a3 3 0 0 1 6 0v4"/>',
  'catalog-contracts':'<path d="M5 3h9l5 5v13H5z M14 3v6h5 M9 13h6 M9 17h4"/>',
  'catalog-prices':'<path d="M3 4h9l9 9-8 8-10-10z M7 8a1 1 0 1 0 2 0 1 1 0 1 0-2 0"/>'
});

function catalogResult(leadingIcon,name,detail,meta,onclick){
  return el('button',{class:'result local-result',type:'button',onclick,title:[name,detail].join('\n')},
    leadingIcon,el('span',{class:'body'},el('span',{class:'title'},name),el('span',{class:'desc'},detail)),
    meta?el('span',{class:'meta'},meta):null);
}

function installCatalog({call, dialog, body, open, msg, updateLink, filePicker, boardFields}) {
  const sections = {contracts:'Документы',purchases:'Закупки',prices:'Закупочные цены'};
  const stages = {inbox:'Входящие',review:'Оценка',planned:'Запланирована',bid:'Участвуем',submitted:'Оферта подана',won:'Выиграли',executing:'Исполнение',completed:'Выполнено',skipped:'Пропускаем',lost:'Не выиграли'};
  const prompts = {contracts:'Поиск документов',purchases:'Поиск закупок',prices:'Товар или артикул'};
  const empty = {contracts:'Документов пока нет',purchases:'Закупок пока нет',prices:'Закупочных цен пока нет'};
  const art=kind=>icon('catalog-'+kind);
  const btn=(label,onclick,cls='btn')=>el('button',{type:'button',class:cls,onclick},label);
  const docs=globalThis.ZakazDocuments;
  const money=n=>n==null?'':purchaseMoney(n);
  const date=s=>s ? globalThis.ZakazLocale.fullTime(s) : '';
  const keyOf=row=>({id:row.id});
  const warning=e=>msg(e.message || String(e));
  const safeLink=(text,url)=>{
    if(!url || !/^https?:\/\//i.test(url))return null;
    return el('a',{href:url,target:'_blank',rel:'noopener noreferrer'},text);
  };
  const side=el('div',{id:'entities',role:'navigation','aria-label':'Разделы приложения'});
  const sideButtons={};
  for (const [kind,label] of Object.entries(sections)){
    if(kind==='prices')continue;
    const b=btn(label,()=>browse(kind),'ghost');
    b.prepend(art(kind)); b.title=kind==='purchases'?'Список и история закупок':label; b.dataset.kind=kind;
    side.append(b);sideButtons[kind]=b;
  }
  $('#new-project-toggle').before(side);
  const main=$('main');
  const catalog=el('section',{id:'catalog',hidden:true});
  const title=el('h1',{});
  const filter=el('input',{class:'workspace-filter',type:'search',maxlength:200,autocomplete:'off'});
  const create=btn('',null,'btn primary create-entry');
  const rows=el('div',{class:'results catalog-results','aria-live':'polite'});
  const back=btn('К закупкам',()=>openPurchasesBoard());
  catalog.append(el('header',{},el('div',{class:'info'},title),filter,back,create),rows);
  let fromRegistry=true;
  const sources=el('div',{class:'entity-tabs document-sources',role:'group','aria-label':'Источник документов',hidden:true});
  for(const [label,source] of [['Из реестра',true],['Мои документы',false]]){
    sources.append(btn(label,()=>{
      if(source===fromRegistry)return;
      fromRegistry=source;
      clearTimeout(debounce);
      list();
    },'ghost'));
  }
  rows.before(sources);
  main.append(catalog);
  let active=null, listing=0, debounce, openPurchase, openPurchasesBoard, purchaseSaved;
  function leave(){
    active=null;listing++;
    clearTimeout(debounce);
    catalog.hidden=true;
    main.classList.remove('show-catalog');
    document.documentElement.classList.remove('in-catalog');
    for(const b of Object.values(sideButtons))b.removeAttribute('aria-current');
  }
  async function browse(kind,query=''){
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
    sources.hidden=kind!=='contracts';
    if(kind==='contracts')fromRegistry=!query;
    filter.placeholder=prompts[kind];filter.setAttribute('aria-label','Поиск · '+sections[kind]);filter.value=query;
    create.hidden=kind==='prices';
    const purchases=kind==='purchases';
    create.replaceChildren(icon('plus'),purchases?'Закупка':'Загрузить документ');
    create.onclick=purchases?()=>edit(null,{standalone:true}):()=>uploadDocument();
    back.hidden=kind!=='prices';
    rows.replaceChildren(el('div',{class:'note'},'Загрузка…'));
    try {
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
    const ref=item.id?'№ '+item.id:'Без закупки';
    if(kind==='prices')return [item.name,item.sku+' · '+item.as_of,money(item.unit_kopecks)+' / '+item.unit];
    if(kind==='contracts')return [item.filename||item.title,[item.filename&&item.title,ref,item.summary].filter(Boolean).join(' · '),
      item.kind&&item.kind!=='other'?docs.kinds[item.kind]:stages[item.stage]];
    if(item.plan||item.product)return [item.title,[purchaseSummary(item),item.plan?.tender&&'Тендер № '+item.plan.tender,
      item.delivery_date&&'Доставка '+item.delivery_date.split('-').reverse().join('.')].filter(Boolean).join(' · '),
      item.plan?orderStates[item.plan.status]:stages[item.stage]];
    return [item.title,[item.id&&!item.id.startsWith('manual-')?ref:'',item.price_kopecks!=null?money(item.price_kopecks):'',
      item.delivery_date&&'Доставка '+item.delivery_date.split('-').reverse().join('.'),item.decision||item.summary].filter(Boolean).join(' · '),stages[item.stage]];
  }
  function resultRow(kind,item,onclick){
    const [name,detail,meta]=summaryFor(kind,item);
    const node=catalogResult(art(kind),name,detail,meta,onclick);
    return kind==='purchases'&&onclick?draggablePurchase(node,{id:item.id}):node;
  }
  async function list(offset=0){
    if(!active)return;
    const request=++listing,kind=active;
    const registry=kind==='contracts'&&fromRegistry;
    const searchKind=registry?'registry_documents':kind;
    if(kind==='contracts'){
      sources.children[0].setAttribute('aria-pressed',String(registry));
      sources.children[1].setAttribute('aria-pressed',String(!registry));
      filter.placeholder=registry?'Файл, номер или название тендера':prompts.contracts;
    }
    try{
      const data=await call('workspace_search',{kind:searchKind,query:filter.value.trim(),offset,
        unique_purchases:true,on_purchases_board:kind==='purchases'});
      if(request!==listing)return;
      const page=data[searchKind];
      if(!offset){rows.replaceChildren();rows.scrollTop=0;}
      rows.querySelector('.more-entities')?.remove();
      if(!page.items.length&&!offset){
        rows.append(el('div',{class:'note'},filter.value.trim()?'Совпадений нет':registry?'В реестре пока нет документов':empty[kind]));
      }
      for(const item of page.items)rows.append(registry?sourceDocumentRow(item,safeLink):resultRow(kind,item,()=>activate(kind,item)));
      if(page.next_offset!=null)rows.append(btn('Показать ещё',()=>list(page.next_offset),'btn more-entities'));
    }catch(e){if(request===listing)rows.replaceChildren(el('div',{class:'note'},e.message));}
  }
  filter.oninput=()=>{listing++;clearTimeout(debounce);debounce=setTimeout(()=>list(),140);};
  filter.onkeydown=e=>{if(e.key==='Enter')rows.querySelector('.result')?.click();};

  // Keep Kanzo's own keyboard handler, selection, highlighting and task opening.
  const search=$('#search'), found=$('#search-results'), searchDialog=$('#search-dialog');
  const normalPick=pick;
  const groups={purchases:sections.purchases,...sections};
  const scopes={all:'Все',tasks:'Задачи',...groups};
  const tabs=el('div',{class:'entity-tabs',role:'group','aria-label':'Где искать'});
  let scope='all',tenderSearch=async()=>[];
  const chooseScope=k=>{
    scope=k;
    for(const b of tabs.children)b.setAttribute('aria-pressed',String(b.dataset.scope===scope));
  };
  for(const [k,label] of Object.entries(scopes)){
    const tab=btn(label,()=>{chooseScope(k);search.focus();runSearch();},'ghost');
    tab.dataset.scope=k; tabs.append(tab);
  }
  found.before(tabs);chooseScope('all');
  search.placeholder='Поиск по задачам, закупкам и документам';
  search.maxLength=200;
  for(const n of [search,searchDialog.firstElementChild,$('#search-open')])n.setAttribute('aria-label','Поиск по всем разделам');
  $('#search-open').title='Поиск по всем разделам (⌘K)';
  new MutationObserver(()=>{if(searchDialog.hidden){++searchRequest;chooseScope('all');}}).observe(searchDialog,{attributes:true,attributeFilter:['hidden']});
  search.addEventListener('input',()=>{searchRequest++;results=[];});
  pick=item=>{
    if(item.openLinked){closeSearch();return item.openLinked();}
    if(!item.entity){leave();return normalPick(item);}
    if(item.more&&item.entity==='purchases'){
      chooseScope('purchases');search.focus();
      return runSearch(item.query===search.value.trim()?item.offset:0);
    }
    closeSearch();
    if(item.more)return browse(item.entity,item.query);
    activate(item.entity,item.row);
  };
  runSearch=async(offset=0)=>{
    if(searchDialog.hidden)return;
    const request=++searchRequest,query=search.value.trim(),kind=scope;
    if(!offset)results=[];
    const [local,tasks,linked]=await Promise.allSettled([
      kind==='tasks'?{}:call('workspace_search',{query,kind,offset,unique_purchases:true}),
      kind==='all'||kind==='tasks'?api('GET','/search?q='+encodeURIComponent(query)):[],
      query&&(kind==='all'||kind==='tasks')?tenderSearch(query,kind):[]
    ]);
    if(request!==searchRequest||searchDialog.hidden)return;
    if(offset&&local.status==='rejected'){
      toast('Не удалось загрузить следующие совпадения.');return;
    }
    if(offset){
      found.lastElementChild.remove();results.pop();selected=results.length;
      for(const row of found.querySelectorAll('.selected'))row.classList.remove('selected');
    }else{
      selected=0;found.replaceChildren();found.scrollTop=0;
    }
    function append(item,row){
      const index=results.length;results.push(item);
      row.classList.toggle('selected',index===selected);
      row.onmousemove=()=>select(index);
      row.onclick=()=>pick(item);
      found.append(row);
    }
    const label=s=>found.append(el('div',{class:'label'},s));
    const shownPurchaseTasks=new Set(),shownIds=new Set();
    for(const row of linked.value||[]){
      if(!shownIds.has(row.root))label('Тендер № '+row.root);
      shownIds.add(row.root);
      if(row.task)shownPurchaseTasks.add(row.task);
      if(row.purchase)shownIds.add(row.purchase);
      append({openLinked:row.open},catalogResult(icon(row.icon),row.title,row.detail,row.status));
    }
    for(const [group,name] of Object.entries(groups)){
      const page=local.value?.[group];
      if(!page?.items.length)continue;
      if(group==='purchases'){
        page.items=page.items.filter(x=>!shownIds.has(x.id));
        if(!page.items.length&&page.next_offset==null)continue;
      }
      if(!offset)label(name);
      const limit=kind==='all'?4:kind==='purchases'?page.items.length:30;
      for(const row of page.items.slice(0,limit)){
        append({entity:group,row},resultRow(group,row));
        if(group==='purchases')for(const id of row.linked_tasks??[row.task])shownPurchaseTasks.add(id);
      }
      if(page.items.length>limit||page.next_offset!=null){
        const more=kind==='purchases'?'Показать ещё':'Все совпадения →';
        append({entity:group,more:true,query,offset:kind==='purchases'?page.next_offset:0},btn(more,null,'result entity-more'));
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
    if([local,tasks,linked].some(r=>r.status==='rejected'))found.append(el('div',{class:'note'},'Часть данных недоступна. Повторите поиск.'));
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
  const input=(name,value='',attrs={})=>el('input',{class:'field',name,value,...attrs});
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
  function submit(label){return el('button',{type:'submit',class:'btn primary'},label);}
  function focus(control){if(control.isConnected){control.focus();control.select?.();}}
  function amount(n){
    return n==null?'':Math.floor(n/100)+','+String(n%100).padStart(2,'0');
  }
  async function edit(record=null,{standalone=false,onSaved}={}){
    const pane=view(record?(record.isTender?'Изменить тендер':'Закупка'):'Новая закупка');
    try{
      const history=record?await call('card_history',keyOf(record)):null;
      if(!current(pane))return;
      const card=history?.items[0]||{revision:0,stage:standalone?'planned':'inbox'};
      if(record&&!card.id)throw new Error('Закупка не найдена');
      if(card.plan)return openPurchase(card);
      const result=card.result||{};
      const stage=el('select',{class:'field',name:'stage'});
      for(const [key,label] of Object.entries(stages))stage.add(new Option(label,key));
      stage.value=card.stage;
      const tender=record&&(record.isTender||(await call('research_board')).items.some(r=>r.id===card.id));
      if(!current(pane))return;
      if(tender){
        $('#purchase-heading').textContent='Изменить тендер';
        stage.replaceChildren(new Option(stages[card.stage],card.stage));
      }
      const manual=standalone||card.id?.startsWith('manual-');
      const product=!tender&&(manual||card.product||record&&['planned','executing','completed'].includes(card.stage))?purchaseFields(card,true):null;
      const url=input('url',card.url,{type:'url',required:!manual,placeholder:'Ссылка на товар или закупку'});
      const id=input('id',card.id||(standalone?'manual-'+crypto.randomUUID():''),{maxlength:80,readonly:!!record,placeholder:'Номер или короткий код'});
      const idField=field(tender?'Идентификатор тендера':'Идентификатор закупки',id);
      const autoId=()=>{
        const fromRegistry=/\/procedure\/form\/view\/([A-Za-z0-9_.-]+)(?:[/?#]|$)/.test(url.value);
        idField.hidden=manual||(!record&&(!url.value||fromRegistry));
        if(!manual&&!record&&fromRegistry)id.value='';
        id.required=!idField.hidden;
      };
      url.oninput=autoId;autoId();
      // An inactive form must neither submit an unfinished draft nor erase saved facts.
      const savedFacts={summary:result.summary||'',evidence_url:result.evidence_url||'',
        revenue:amount(result.revenue_kopecks),cost:amount(result.cost_kopecks)};
      const outcome=el('section',{class:'section purchase-section'},
        el('h3',{},'Исполнение договора'),
        field('Что выполнено',el('textarea',{class:'field',name:'summary',rows:2,maxlength:4000,required:true},savedFacts.summary)),
        field('Ссылка на акт или отчёт',input('evidence_url',savedFacts.evidence_url,{type:'url'})),
        line(field('Фактическая выручка, ₽',input('revenue',savedFacts.revenue,{inputmode:'decimal'})),
             field('Фактические затраты, ₽',input('cost',savedFacts.cost,{inputmode:'decimal'}))));
      const note=el('textarea',{class:'field purchase-note',name:'decision',rows:2,
        placeholder:manual?'Условия и детали':'Участвуем или пропускаем и почему'},card.decision||'');
      note.oninput=()=>fit(note);
      const form=el('form',{},
        field('Название',input('title',card.title,{required:true,maxlength:500,placeholder:'Что закупают'})),
        product?product.fields:field('Ссылка',url),idField,
        line(product?null:field('Цена, ₽',input('price',amount(card.price_kopecks),{inputmode:'decimal'})),
             field('Дата доставки',input('delivery_date',card.delivery_date||'',{type:'date'}))),
        field(manual?'Статус закупки':'Статус тендера',stage),
        field(manual?'Заметка':'Решение об участии',note),
        field(manual?'Ссылка к заметке':'Ссылка на обоснование',input('decision_url',card.decision_url,{type:'url'})),
        actions(submit(record?'Сохранить':'Сохранить закупку'),record&&!tender?btn('Документы',()=>files(record)):null));
      stage.onchange=()=>{
        if(stage.value==='completed')form.lastElementChild.before(outcome);
        else outcome.remove();
      };
      stage.onchange();
      pane.append(form);
      if(record)boardFields.editor(pane,'purchases',card.id);
      fit(note);
      if(history){
        const changes=new Map(history.changes?.map(c=>[c.revision,c]));
        pane.append(el('section',{class:'section purchase-section'},el('h3',{},'История изменений'),
          ...history.items.map(v=>el('div',{class:'history-entry'},
            el('small',{},purchaseChange(changes.get(v.revision)||v,s=>stages[s])),el('div',{},v.title),
            v.decision?el('p',{},v.decision):null,v.result?.summary?el('p',{},v.result.summary):null,
            el('div',{},[v.result?.revenue_kopecks!=null?'Выручка '+money(v.result.revenue_kopecks):'',v.result?.cost_kopecks!=null?'Затраты '+money(v.result.cost_kopecks):''].filter(Boolean).join(' · ')),
            actions(safeLink('Источник',v.url),safeLink('Решение',v.decision_url),safeLink('Акт',v.result?.evidence_url))))));
        if(!record.task)pane.append(btn('Найти или создать задачу',()=>publish(record)));
      }
      let revision=card.revision;
      bindSave(pane,form,async data=>{
        const saved=await call('purchase_save',{...savedFacts,...data,...product?.read(),revision});
        revision=saved.revision;
        if(!current(pane))return;
        if(onSaved){await onSaved(saved);await loadBoard();return;}
        dialog.close();toast(tender?'Тендер сохранён':'Закупка сохранена');
        await purchaseSaved?.(saved,record?.task);
        await loadBoard();await list();
        if(!record&&saved.task)await (saved.product&&openPurchase?openPurchase(saved):openTask(saved.task));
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
  async function choosePurchase({title,onSelect,onPurchasesBoard=false,exclude=[],onCreate}={}){
    const pane=view(title);
    pane.classList.add('purchase-picker');
    const searchBox=el('input',{type:'search',class:'workspace-filter',placeholder:'Найти закупку',
      'aria-label':'Найти закупку',maxlength:200,autocomplete:'off'});
    const listBox=el('div',{class:'results'});
    pane.append(searchBox,listBox);
    if(onCreate){
      const create=btn('Новая закупка',onCreate,'btn primary create-entry');
      create.prepend(icon('plus'));
      pane.append(el('div',{class:'row'},create));
    }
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
        const res=await call('workspace_search',{kind:'purchases',query:searchBox.value,offset,
          unique_purchases:true,on_purchases_board:onPurchasesBoard});
        if(request!==n||!current(pane))return;
        const page=res.purchases;
        if(!offset)listBox.replaceChildren();
        listBox.querySelector('.more-entities')?.remove();
        for(const row of page.items.filter(row=>!exclude.includes(row.id)))listBox.append(resultRow('purchases',row,()=>selectRow(row)));
        if(page.next_offset!=null)listBox.append(btn('Ещё',()=>show(page.next_offset),'btn more-entities'));
        if(!listBox.children.length)listBox.append(el('p',{},'Нет подходящих закупок'));
      }catch(error){if(current(pane))warning(error);}
    }
    searchBox.oninput=()=>{request++;clearTimeout(timer);timer=setTimeout(()=>show(0),140);};
    focus(searchBox);await show(0);
  }

  const chooseFile=()=>el('input',{name:'file',type:'file','aria-label':'Выбрать файл'});
  const tooMany=()=>msg('Выберите один файл для создания документа.');
  async function refreshDocuments(){
    if(active==='contracts')fromRegistry=false;
    await list();
    if(state.task)await updateLink();
  }
  function uploadDocument(item={},initialFile=null){
    const pane=view('Новый документ');
    const source=chooseFile(),picker=filePicker(source);
    const title=input('title','',{required:true,maxlength:255});
    const save=submit('Создать документ');
    const status=el('p',{role:'status'});
    const fields=el('div',{class:'document-name-fields',hidden:true},field('Название документа',title),actions(save));
    const form=el('form',{},picker,fields,status);
    pane.append(form);
    let selected;
    const pickFile=file=>{
      if(!file||save.disabled)return;
      selected=file;status.textContent='';
      picker.querySelector('.file-name').textContent=file.name;
      picker.querySelector('.btn').textContent='Заменить файл';
      title.value=docs.nameOf(file);
      fields.hidden=false;focus(title);
    };
    source.onchange=()=>pickFile(source.files[0]);
    docs.bindDrop(pane,()=>current(pane)&&!save.disabled,pickFile,tooMany);
    if(initialFile)pickFile(initialFile);
    else source.focus();
    form.onsubmit=async event=>{
      event.preventDefault();
      if(save.disabled||!selected)return;
      save.disabled=source.disabled=title.disabled=true;
      status.textContent='Документ сохраняется…';
      let saved;
      try{saved=await docs.upload(selected,{title:title.value,purchase:item.id});}
      catch(error){
        status.textContent=error.message;
        save.disabled=source.disabled=title.disabled=false;
        return;
      }
      if(current(pane)){
        if(item.id){dialog.close();toast('Документ добавлен');}
        else await documentDetails(saved);
      }
      await refreshDocuments().catch(error=>toast(error.message));
    };
  }

  function addDocument(item,file=null){
    if(file)return uploadDocument(item,file);
    const pane=view('Добавить документ');
    pane.classList.add('purchase-picker');
    const searchBox=input('query','',{type:'search',class:'workspace-filter',placeholder:'Поиск документов',
      'aria-label':'Поиск документов',maxlength:200,autocomplete:'off'});
    const source=chooseFile();
    const listBox=el('div',{class:'results'});
    pane.append(searchBox,listBox,actions(filePicker(source)));
    const createFile=selected=>{if(selected&&current(pane)&&!linking)uploadDocument(item,selected);};
    source.onchange=()=>createFile(source.files[0]);
    docs.bindDrop(pane,()=>current(pane)&&!linking,createFile,tooMany);
    let request=0,timer,linking=false;
    async function attach(row){
      if(linking||!current(pane))return;
      linking=true;msg('');
      try{
        await call('document_link',{document:row.document,revision:row.revision,id:item.id});
      }catch(error){
        if(current(pane))warning(error);
        linking=false;return;
      }
      if(current(pane)){dialog.close();toast('Документ добавлен');}
      await refreshDocuments().catch(error=>toast(error.message));
    }
    async function load(offset=0){
      const token=++request;
      try{
        const {contracts}=await call('workspace_search',{kind:'contracts',query:searchBox.value.trim(),offset});
        if(token!==request||!current(pane))return;
        if(!offset)listBox.replaceChildren();
        listBox.querySelector('.more-entities')?.remove();
        for(const row of contracts.items){
          if(!row.document||row.id===item.id)continue;
          const previous=row.id?(row.title||'Закупка № '+row.id):'';
          listBox.append(catalogResult(art('contracts'),row.filename,previous,row.id?'Перенести сюда':null,()=>attach(row)));
        }
        if(contracts.next_offset!=null)listBox.append(btn('Показать ещё',()=>load(contracts.next_offset),'btn more-entities'));
        if(!listBox.children.length)listBox.append(el('p',{},'Документы для добавления не найдены'));
      }catch(error){if(token===request&&current(pane))warning(error);}
    }
    searchBox.oninput=()=>{
      request++;clearTimeout(timer);listBox.replaceChildren();timer=setTimeout(()=>load(),140);
    };
    focus(searchBox);load();
  }

  async function documentDetails(item){
    const pane=view('Документ');
    const download=el('a',{href:docs.fileUrl(item),download:item.filename},item.filename);
    const label=[item.kind!=='other'&&docs.kinds[item.kind],item.size_bytes&&docs.size(item.size_bytes)].filter(Boolean).join(' · ');
    pane.append(el('h3',{},item.filename),el('p',{},label),download);
    const bind=btn(item.id?'Изменить связь':'Привязать к закупке',()=>choosePurchase({
      title:'К какой закупке привязать документ?',
      onSelect:purchase=>change(keyOf(purchase),purchase.title)
    }));
    const unlink=btn('Убрать связь',()=>change({id:null},null));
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
    const more=btn('Ещё документы',()=>load(more.dataset.offset));more.hidden=true;
    const headline=el('strong',{},item.title||'');
    const links=actions(btn(item.isTender?'Изменить тендер':'Изменить закупку',()=>edit(item)));
    if(openPurchase)links.append(btn(item.isTender?'Тендер':'Закупка',()=>openPurchase(item)));
    pane.append(headline,links);
    if(item.isTender||item.source_key?.startsWith('estore:')){
      const registry=tenderDocuments(item,{call,link:safeLink,button:btn});
      pane.append(registry.node);
      registry.load();
    }
    pane.append(listBox,more,actions(btn('Добавить документ',()=>addDocument(item))));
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
        if(!all.length)listBox.append(el('li',{},'Вы ещё не добавляли документы.'));
        more.hidden=page.next_offset==null;
        more.dataset.offset=page.next_offset;
      }catch(error){if(current(pane))warning(error);}
    }
    await load();
  }
  docs.bindDrop(catalog,()=>active==='contracts'&&!dialog.open,file=>uploadDocument({},file),()=>toast('Перетащите один файл за раз.'));
  async function activate(kind,item){
    if(kind==='contracts')return item.document?documentDetails(item):files(item);
    if(kind==='prices'){
      const pane=view('Закупочная цена');
      pane.append(el('strong',{},item.name),el('p',{},item.sku),
        el('h3',{},money(item.unit_kopecks)+' / '+item.unit),el('p',{},'Цена на '+item.as_of),
        actions(btn('Все закупочные цены',()=>browse('prices'))));
      return;
    }
    return openPurchase?openPurchase(item):edit(item);
  }
  dialog.addEventListener('mousedown',e=>e.stopPropagation());
  // Consume old bookmarks once. Kanzo owns the project/task hash.
  const params=new URLSearchParams(location.search);
  const section=params.get('section');
  if(section&&section!=='tenders'){
    const id=params.get('id')||'';
    history.replaceState(null,'','/'+location.hash);
    if(section==='edit')edit(id?{id}:null);
    else if(section==='contracts'&&id)files({id});
    else if(Object.hasOwn(sections,section))browse(section);
  }
  return {browse,leave,edit,files,list,choosePurchase,addDocument,stageTitle:stage=>stages[stage],
    setTenderSearch:handler=>{tenderSearch=handler;},
    setPurchaseSaved:handler=>{purchaseSaved=handler;},
    setPurchaseOpener:handler=>{openPurchase=handler;},setPurchasesBoardOpener:handler=>{openPurchasesBoard=handler;}};
}
