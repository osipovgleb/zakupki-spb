// Column ids, not translated labels or row data, are stored on this device.
const feedColumns={
  title:['Закупка',230],customer:['Заказчик',150],max_sum:['Цена',116,'money'],
  published:['Размещено',124,'time'],deadline:['Срок, МСК',124,'time'],
  offer_count:['Оферты',94,'number'],phase:['Исследование',176],
  number:['Номер закупки',143],id:['ID',82],status:['Статус',130],
  lowest_on_page:['Мин. оферта',126,'money',true],delivery_place:['Место поставки',214,'text',true],
  delivery_period:['Срок поставки',170,'text',true],contract_deadline:['Срок исполнения',149,'date',true],
  description:['Описание',240,'text',true],item_count:['Позиций',89,'number',true],
  items:['Названия позиций',224,'text',true],file_count:['Файлов',85,'number',true],
  files:['Документы',200,'text',true],okpd2:['ОКПД2',178,'text',true],ktru:['КТРУ',150,'text',true],
  kkn:['ККН',145,'text',true],mnn:['МНН',150,'text',true]
};
function feedColumn(key){
  if(typeof key!=='string')return;
  if(Object.hasOwn(feedColumns,key))return feedColumns[key];
  if(!/^field:[^\n]*\n.+$/s.test(key))return;
  const label=key.slice(key.indexOf('\n')+1);
  const type=/\(руб\.\):?$/i.test(label)?'money':/^Размер аванса/.test(label)?'number':/^Дата /.test(label)?'date':'text';
  return [label,205,type,true];
}
function feedLayout(saved){
  const keys=[...new Set(Array.isArray(saved?.keys)?saved.keys.filter(feedColumn):[])];
  if(!keys.some(k=>k!=='phase'))return {
    keys:['title','customer','max_sum','published','deadline','offer_count','phase'],sort:'published',desc:true
  };
  if(!keys.includes(saved.sort))return {keys,sort:keys.includes('published')?'published':keys[0],desc:keys.includes('published')};
  return {keys,sort:saved.sort,desc:saved.desc===true};
}
function moveFeedColumn(keys,from,target,after){
  const origin=keys.indexOf(from),destination=keys.indexOf(target);
  if(origin<0||destination<0||origin===destination)return keys;
  const index=destination+Number(after)-Number(origin<destination);
  if(index===origin)return keys;
  const order=keys.slice();
  order.splice(origin,1);
  order.splice(index,0,from);
  return order;
}
function installFeedColumnDrag(list,horizontal,move){
  let source,target,edge;
  function mark(next,side){
    if(target===next&&edge===side)return;
    if(target)delete target.dataset.columnEdge;
    target=next;edge=side;
    if(target)target.dataset.columnEdge=edge;
  }
  function clear(){
    source?.classList.remove('feed-column-dragging');
    source=null;
    mark(null);
  }
  function aim(event){
    const row=event.target.closest('[data-column]');
    if(!row||row===source||!list.contains(row)){mark(null);return;}
    const rect=row.getBoundingClientRect();
    const after=horizontal?event.clientX>=rect.left+rect.width/2:event.clientY>=rect.top+rect.height/2;
    mark(row,after?'after':'before');
  }
  list.ondragstart=event=>{
    const handle=event.target.closest('[data-column-handle]');
    if(!handle?.draggable||!list.contains(handle))return;
    source=handle.closest('[data-column]');
    source.classList.add('feed-column-dragging');
    event.dataTransfer.effectAllowed='move';
    event.dataTransfer.setData('text/plain','Столбец');
  };
  list.ondragover=event=>{
    if(!source)return;
    event.preventDefault();
    aim(event);
    event.dataTransfer.dropEffect=target?'move':'none';
  };
  list.ondragleave=event=>{
    if(!list.contains(event.relatedTarget))mark(null);
  };
  list.ondrop=event=>{
    if(!source)return;
    event.preventDefault();
    aim(event);
    const from=source.dataset.column,to=target?.dataset.column,after=edge==='after';
    clear();
    if(to)move(from,to,after);
  };
  list.ondragend=clear;
  return ()=>Boolean(source&&list.isConnected);
}
function feedStamp(seconds){
  if(!seconds)return '';
  const parts=new Intl.DateTimeFormat('ru-RU',{timeZone:'Europe/Moscow',day:'2-digit',month:'2-digit',
    hour:'2-digit',minute:'2-digit',hourCycle:'h23'}).formatToParts(seconds*1000);
  const p=Object.fromEntries(parts.map(part=>[part.type,part.value]));
  return p.day+'.'+p.month+' · '+p.hour+':'+p.minute;
}
const feedCollator=new Intl.Collator('ru',{numeric:true,sensitivity:'base'});
function feedNumber(value){
  const text=String(value).replace(/[\s%₽]/g,'').replace(',','.');
  return text&&Number.isFinite(Number(text))?Number(text):null;
}
function feedDate(value){
  const text=String(value).trim();
  const iso=/^(\d{4}-\d{2}-\d{2})(?:$|[T\s])/.exec(text);
  if(iso)return iso[1];
  const ru=/^(\d{2})\.(\d{2})\.(\d{4})(?:$|[T\s])/.exec(text);
  return ru?ru[3]+'-'+ru[2]+'-'+ru[1]:null;
}
function feedText(value){
  return String(value??'').trim().toLowerCase().replaceAll('ё','е');
}
function feedFilterMode(key){
  if(['customer','status','phase'].includes(key))return 'choices';
  if(key==='offer_count')return 'offers';
  const type=feedColumn(key)[2];
  if(type==='time'||type==='date')return 'date';
  if(type==='number'||type==='money')return 'number';
  return 'text';
}
function feedMatches(value,filter){
  if(filter.choices)return filter.choices.has(String(value??'').trim());
  if(filter.query){
    const text=feedText(value);
    return feedText(filter.query).split(/\s+/).every(word=>text.includes(word));
  }
  const normalized=filter.date?feedDate(value):feedNumber(value);
  return normalized!=null&&(filter.min==null||normalized>=filter.min)&&(filter.max==null||normalized<=filter.max);
}
function feedSort(rows,key,desc,value){
  const type=feedColumn(key)[2];
  const normalize=v=>{
    if(v==null||v==='')return null;
    if(type==='number'||type==='money')return feedNumber(v);
    if(type==='date')return String(v).replace(/^(\d\d)\.(\d\d)\.(\d{4})/,'$3-$2-$1');
    return v;
  };
  const values=new Map(rows.map(row=>[row,normalize(value(row,key))]));
  return rows.sort((a,b)=>{
    const x=values.get(a),y=values.get(b);
    if(x==null||y==null)return (x==null)-(y==null);
    return (desc?-1:1)*(typeof x==='number'?x-y:feedCollator.compare(x,y));
  });
}

function installFeedTable({call,open,body,dialog,button,container,drawer,phases,stageTitle,recordFor,act,archive,activity,isEnqueueing=()=>false,at,local,money,redraw,apply,msg}){
  const storageKey='zakaz.feed.table.v1';
  const filters=new Map();
  let layout=feedLayout(), extras={}, loaded='', request=0, source=[];
  let draggingHeader=()=>false;
  try{layout=feedLayout(JSON.parse(localStorage.getItem(storageKey)));}catch{}
  function save(next){
    layout=feedLayout(next);
    try{localStorage.setItem(storageKey,JSON.stringify(layout));}
    catch{toast('Не удалось сохранить вид таблицы на устройстве');}
  }
  async function load(version){
    const seq=++request;
    const columns=[...new Set([...layout.keys,...filters.keys()])].filter(key=>feedColumn(key)[3]).sort();
    const signature=columns.length?JSON.stringify([columns,version]):'[]';
    if(signature===loaded)return false;
    const next=columns.length?await call('registry_columns',{columns}):{rows:{}};
    if(seq!==request)return false;
    extras=next.rows;
    loaded=signature;
    return true;
  }
  function value(row,key){
    switch(key){
      case 'phase':{
        const record=recordFor(row);
        if(record&&typeof studyLabel==='function'&&(record.in_research||record.destination||record.workflow||record.archived))return studyLabel(record);
        if(record?.in_research===false&&record.purchase_stage)return stageTitle(record.purchase_stage);
        return record?(phases[record.phase]||'Открыть'):null;
      }
      case 'lowest_on_page':if(row.offer_count===0)return null;
    }
    return feedColumn(key)[3]?extras[row.id]?.[key]:row[key];
  }
  function filterRows(rows){
    source=rows;
    const applied=[...filters];
    return applied.length?rows.filter(row=>applied.every(([key,filter])=>feedMatches(filterValue(row,key),filter))):rows;
  }
  function filterValue(row,key){
    const raw=value(row,key);
    return key==='phase'?raw??'Без исследования':raw;
  }
  function clearFilters(){
    filters.clear();
    redraw();
  }
  function filterLabel(key){
    return key==='max_sum'?'Цена и оферты':feedColumn(key)[0];
  }
  function markFilter(control,key){
    const active=filters.has(key)||(key==='max_sum'&&filters.has('offer_count'));
    control.dataset.filtered=String(active);
    control.setAttribute('aria-label','Фильтр · '+filterLabel(key)+(active?' · применён':''));
  }
  function filterButton(key,text=''){
    const control=button(text,event=>editFilter(key,event.currentTarget),
      text?'btn feed-filter-fallback':'feed-filter-toggle');
    const glyph=el('span',{class:'icon','aria-hidden':'true'});
    glyph.innerHTML='<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 5h16l-6 7v6l-4 2v-8Z"/></svg>';
    control.prepend(glyph);
    control.dataset.filterKey=key;
    control.title='Фильтр · '+filterLabel(key);
    control.setAttribute('aria-haspopup','dialog');
    markFilter(control,key);
    return control;
  }
  function filterField(key){
    const current=filters.get(key);
    const mode=feedFilterMode(key);
    if(mode==='choices'){
      const selected=new Set(current?.choices);
      const options=[...new Set([...selected,...source.map(row=>String(filterValue(row,key)??'').trim()).filter(Boolean)])]
        .sort(feedCollator.compare);
      const search=el('input',{type:'search',class:'workspace-filter',placeholder:'Найти в списке','aria-label':'Найти в списке'});
      const list=el('div',{class:'results feed-filter-values','aria-label':filterLabel(key)});
      function renderOptions(){
        const query=feedText(search.value);
        const matches=options.filter(option=>feedText(option).includes(query));
        list.replaceChildren(...matches.map(option=>{
          const check=el('span',{class:'meta','aria-hidden':'true'},icon('check'));
          const row=el('button',{type:'button',class:'result',title:option,onclick:()=>{
            if(selected.has(option))selected.delete(option);else selected.add(option);
            paintSelection();
          }},el('span',{class:'body'},el('span',{class:'title'},option)),check);
          function paintSelection(){
            const active=selected.has(option);
            row.classList.toggle('selected',active);
            row.setAttribute('aria-pressed',String(active));
            check.hidden=!active;
          }
          paintSelection();
          return row;
        }));
        if(!matches.length)list.append(el('div',{class:'note'},query?'Совпадений нет':'В ленте пока нет значений'));
      }
      search.oninput=renderOptions;
      renderOptions();
      return {node:el('div',{class:'feed-filter-choices'},search,list),first:search,
        read:()=>selected.size?{choices:selected}:null};
    }
    if(mode==='offers'){
      const select=el('select',{class:'field','aria-label':'Оферты'});
      for(const [key,title] of [['','Все оферты'],['0','Без оферт'],['1','До 1 оферты'],['3','До 3 оферт']]){
        select.add(new Option(title,key));
      }
      select.value=current?.to??'';
      return {node:el('label',{},'Оферты',select),first:select,
        read:()=>select.value===''?null:{max:Number(select.value),to:select.value}};
    }
    if(mode==='text'){
      const input=el('input',{type:'search',class:'workspace-filter',value:current?.query??'',placeholder:'Введите текст'});
      return {node:el('label',{},'Содержит',input),first:input,
        read:()=>input.value.trim()?{query:input.value.trim()}:null};
    }
    const date=mode==='date',moneyColumn=feedColumn(key)[2]==='money';
    const props=date?{type:'date'}:{inputmode:moneyColumn?'decimal':'numeric',placeholder:moneyColumn?'₽':null};
    const from=el('input',{class:'field',value:current?.from??'',...props});
    const to=el('input',{class:'field',value:current?.to??'',...props});
    const node=el('div',{class:'feed-filter-range'},el('label',{},date?'С':'От',from),el('label',{},date?'По':'До',to));
    return {node,first:from,read:()=>{
      const lower=from.value.trim(),upper=to.value.trim();
      if(!lower&&!upper)return null;
      const parse=date?feedDate:feedNumber;
      const min=lower?parse(lower):null,max=upper?parse(upper):null;
      if(lower&&min==null||upper&&max==null||min!=null&&max!=null&&max<min||!date&&(min<0||max<0)){
        throw new Error(date?'Проверьте диапазон дат.':moneyColumn?'Проверьте диапазон цен.':'Проверьте диапазон.');
      }
      return {from:lower,to:upper,min,max,date};
    }};
  }
  function editFilter(key,trigger){
    const anchor=trigger.getBoundingClientRect();
    open(filterLabel(key));
    const keys=key==='max_sum'?['max_sum','offer_count']:[key];
    const fields=keys.map(filterField);
    const save=el('button',{type:'submit',class:'btn primary'},'Применить');
    const form=el('form',{class:'feed-filter-form'},...fields.map(field=>field.node),
      el('div',{class:'entity-actions'},button('Сбросить',()=>commit([])),save));
    function commit(next){
      for(const [index,id] of keys.entries()){
        if(next[index])filters.set(id,next[index]);else filters.delete(id);
      }
      dialog.close();redraw();
      const nextButton=[...container.querySelectorAll('.feed-filter-toggle')]
        .find(control=>control.dataset.filterKey===key);
      (nextButton||trigger).focus({preventScroll:true});
    }
    form.onsubmit=e=>{
      e.preventDefault();
      try{commit(fields.map(field=>field.read()));}
      catch(error){msg(error.message);}
    };
    body.append(form);
    const {offsetWidth:width,offsetHeight:height}=dialog;
    const left=Math.max(12,Math.min(anchor.right-width,window.innerWidth-width-12));
    const top=anchor.bottom+height+18<=window.innerHeight?anchor.bottom+6:Math.max(12,anchor.top-height-6);
    dialog.style.setProperty('--feed-filter-left',left+'px');
    dialog.style.setProperty('--feed-filter-top',top+'px');
    fields[0].first.focus({preventScroll:true});
  }
  function cellClass(key){
    const type=feedColumn(key)[2];
    if(type==='money'||type==='number')return 'feed-numeric feed-'+type;
    return key.startsWith('field:')||key==='title'?'':'feed-'+key;
  }
  function header(key){
    const [label]=feedColumn(key),active=layout.sort===key;
    const th=el('th',{scope:'col',class:cellClass(key),'data-column':key});
    if(active)th.setAttribute('aria-sort',layout.desc?'descending':'ascending');
    const desc=active?!layout.desc:['max_sum','published'].includes(key);
    const control=button('',()=>{
      save({...layout,sort:key,desc});
      redraw();
    },'feed-sort');
    control.draggable=layout.keys.length>1;
    control.title=label+' · '+(desc?'По убыванию':'По возрастанию')+(control.draggable?' · Перетащить столбец':'');
    control.setAttribute('data-column-handle','');
    control.append(el('span',{},label),el('span',{'aria-hidden':true},(active?layout.desc:desc)?'↓':'↑'));
    th.append(key!=='title'
      ?el('div',{class:'feed-column-heading'},control,filterButton(key))
      :control);
    return th;
  }
  function cell(row,key,opener,now){
    const v=value(row,key);
    const urgent=key==='deadline'&&v&&(at(v)-now)<180*60*1000;
    const td=el('td',{class:cellClass(key)+(urgent?' urgent':''),'data-column':key});
    if(key==='phase'){
      const busy=isEnqueueing(row);
      if(row.excluded){
        td.append(archive(row));
        return td;
      }
      const control=button(busy?'Добавляем…':v||'Исследовать',()=>act(row,control),v?'btn tracked':'btn');
      control.title=v?'Открыть карточку тендера':'Добавить на доску «Исследования» и поручить главному агенту на Mac';
      const record=v&&recordFor(row);
      const change=record?.in_research===false&&record.stage_change&&
        stageTitle(record.stage_change.stage)===v&&record.stage_change;
      if(change){
        control.title=purchaseChange(change,stageTitle)+'\n'+control.title;
        control.setAttribute('aria-description',control.title);
      }
      control.dataset.researchId=row.id;
      control.disabled=busy;
      td.append(control);
      if(archive)td.append(archive(row,busy));
      const status=change?historyAuthor(change.actor):record&&record.in_research!==false&&activity?.(record);
      if(status)td.append(el('small',{class:'feed-owner',title:status},status));
      return td;
    }
    const type=feedColumn(key)[2];
    const amount=type==='money'?feedNumber(v):null;
    const text=v==null||v===''?'—':type==='time'?local(at(v),true).replace(',',''):
      amount!=null?money(amount):String(v);
    if(opener){
      const b=button(text,()=>drawer.show(row),'feed-title');
      b.dataset.id=row.id;
      if(key!=='title')b.setAttribute('aria-label',text+' · Открыть закупку № '+row.number);
      b.title='Сведения из реестра';
      b.setAttribute('aria-controls','registry-drawer');
      b.setAttribute('aria-expanded',String(drawer.id()===row.id));
      td.append(b);
    }else td.append(text);
    return td;
  }
  function render(rows,limit,now){
    const {sort,desc}=layout;
    const keys=rows[0]?.excluded&&!layout.keys.includes('phase')?[...layout.keys,'phase']:layout.keys;
    feedSort(rows,sort,desc,value);
    const table=el('table',{class:'feed-table','aria-label':'Тендеры'});
    const cols=el('colgroup',{}),headers=el('tr',{}),tbody=el('tbody',{});
    draggingHeader=installFeedColumnDrag(headers,true,(from,to,after)=>{
      const order=moveFeedColumn(layout.keys,from,to,after);
      if(order===layout.keys)return;
      save({...layout,keys:order});
      redraw({keepPosition:true});
    });
    const openKey=keys.includes('title')?'title':keys.find(k=>k!=='phase');
    table.style.minWidth=keys.reduce((n,key)=>n+feedColumn(key)[1],0)+'px';
    for(const key of keys){
      const col=el('col',{});
      if(key!==openKey)col.style.width=feedColumn(key)[1]+'px';
      cols.append(col);
      headers.append(header(key));
    }
    for(const row of rows.slice(0,limit)){
      const tr=el('tr',{class:'feed-row'},...keys.map(key=>cell(row,key,key===openKey,now)));
      tr.onclick=event=>{
        if(!event.target.closest('button')&&!window.getSelection()?.toString())drawer.show(row);
      };
      tbody.append(draggablePurchase(tr,{id:row.id,title:row.title,from_feed:true,excluded:!!row.excluded}));
    }
    table.append(cols,el('thead',{},headers),tbody);
    container.append(table);
  }
  async function edit(){
    open('Столбцы таблицы');
    let draft={...layout,keys:[...layout.keys]};
    const shown=el('div',{class:'feed-options'});
    const available=el('div',{class:'feed-options'});
    const filter=el('input',{class:'workspace-filter',type:'search',placeholder:'Найти столбец','aria-label':'Найти столбец'});
    const count=el('span',{});
    const notice=el('small',{role:'status'},'Читаем поля из карточек…');
    const catalog=new Set([...Object.keys(feedColumns),...layout.keys]);
    const reset=button('По умолчанию',()=>{draft=feedLayout();filter.value='';paint();});
    const confirm=button('Применить',()=>{
      save(draft);
      dialog.close();
      apply();
    },'btn primary');
    const picker=el('div',{class:'feed-picker'},
      el('div',{class:'feed-panes'},
        el('section',{},el('h4',{},'В таблице ',count),shown),
        el('section',{},el('h4',{},'Доступные столбцы'),filter,available,notice)),
      el('div',{class:'feed-footer'},reset,confirm));
    body.append(picker);
    function paintAvailable(){
      const scroll=available.scrollTop;
      const query=filter.value.trim().toLocaleLowerCase('ru');
      const matches=[...catalog].filter(key=>!draft.keys.includes(key)&&
        (feedColumn(key)[0]+' '+key).toLocaleLowerCase('ru').includes(query));
      available.replaceChildren();
      let group='';
      for(const key of matches){
        const label=feedColumn(key)[0];
        const section=key.startsWith('field:')?key.slice(6,key.indexOf('\n')):'';
        if(section!==group){
          available.append(el('h5',{},section));
          group=section;
        }
        const add=button('',()=>{
          draft.keys.push(key);paint();
          shown.scrollTop=shown.scrollHeight;
        },'ghost feed-add');
        add.append(icon('plus'),el('span',{},label));
        add.setAttribute('aria-label','Добавить столбец «'+label+'»');
        available.append(add);
      }
      if(!matches.length)available.append(el('p',{},query?'Совпадений нет':'Все столбцы добавлены'));
      available.scrollTop=scroll;
    }
    function reveal(row){
      if(!row)return;
      const list=shown.getBoundingClientRect(),item=row.getBoundingClientRect();
      if(item.top<list.top)shown.scrollTop+=item.top-list.top;
      if(item.bottom>list.bottom)shown.scrollTop+=item.bottom-list.bottom;
    }
    function paint(){
      const keys=draft.keys;
      const scroll=shown.scrollTop;
      count.textContent=String(keys.length);
      shown.replaceChildren();
      const last=keys.filter(key=>key!=='phase').length===1;
      keys.forEach((key,i)=>{
        const label=feedColumn(key)[0];
        function action(symbol,hint,disabled,offset){
          const b=button(symbol,()=>{
            keys.splice(i,1);
            if(offset)keys.splice(i+offset,0,key);
            paint();
            if(offset){
              const moved=shown.children[i+offset];
              reveal(moved);
              moved?.focus({preventScroll:true});
            }
          },'ghost');
          b.disabled=disabled;
          b.title=hint+' «'+label+'»';
          b.setAttribute('aria-label',b.title);
          return b;
        }
        shown.append(el('div',{class:'feed-option',tabindex:-1,'data-column':key},
          el('span',{title:keys.length>1?label+' · Перетащить столбец':label,
            draggable:keys.length>1?'true':null,'data-column-handle':''},label),
          action('↑','Выше',i===0,-1),action('↓','Ниже',i===keys.length-1,1),
          action(icon('close'),'Скрыть',last&&key!=='phase',0)));
      });
      shown.scrollTop=scroll;
      paintAvailable();
    }
    installFeedColumnDrag(shown,false,(from,to,after)=>{
      const order=moveFeedColumn(draft.keys,from,to,after);
      if(order===draft.keys)return;
      draft.keys=order;
      paint();
      const moved=shown.children[order.indexOf(from)];
      reveal(moved);
      moved.focus({preventScroll:true});
    });
    filter.oninput=paintAvailable;
    paint();
    filter.focus({preventScroll:true});
    try{
      const {fields}=await call('registry_columns',{columns:[]});
      if(!picker.isConnected||!dialog.open)return;
      for(const key of fields)if(feedColumn(key))catalog.add(key);
      notice.remove();paintAvailable();
    }catch{notice.textContent='Не удалось прочитать дополнительные поля карточек.';}
  }
  return {load,render,edit,filterRows,filterButton,markFilter,clearFilters,
    hasFilters:()=>filters.size>0,hasPrice:()=>layout.keys.includes('max_sum'),isDragging:()=>draggingHeader()};
}
