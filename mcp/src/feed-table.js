// Column ids, not translated labels or row data, are stored on this device.
const feedColumns={
  title:['Закупка',230],customer:['Заказчик',150],max_sum:['Цена до',116,'money'],
  published:['Размещено',105,'time'],deadline:['Срок, МСК',107,'time'],
  offer_count:['Оферты',79,'number'],phase:['Исследование',128],
  number:['Номер закупки',143],id:['ID',82],status:['Статус',130],
  profit:['Прибыль (прогноз)',143,'money'],roi:['Рентабельность, %',155,'number'],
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
function feedStamp(seconds){
  if(!seconds)return '';
  const parts=new Intl.DateTimeFormat('ru-RU',{timeZone:'Europe/Moscow',day:'2-digit',month:'2-digit',
    hour:'2-digit',minute:'2-digit',hourCycle:'h23'}).formatToParts(seconds*1000);
  const p=Object.fromEntries(parts.map(part=>[part.type,part.value]));
  return p.day+'.'+p.month+' '+Number(p.hour)+':'+p.minute;
}
const feedCollator=new Intl.Collator('ru',{numeric:true,sensitivity:'base'});
function feedNumber(value){
  const text=String(value).replace(/[\s%₽]/g,'').replace(',','.');
  return text&&Number.isFinite(Number(text))?Number(text):null;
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

function installFeedTable({call,open,body,dialog,button,container,drawer,phases,recordFor,act,at,local,money,redraw,apply}){
  const storageKey='zakaz.feed.table.v1';
  let layout=feedLayout(), extras={}, loaded='', request=0;
  try{layout=feedLayout(JSON.parse(localStorage.getItem(storageKey)));}catch{}
  function save(next){
    layout=feedLayout(next);
    try{localStorage.setItem(storageKey,JSON.stringify(layout));}
    catch{toast('Не удалось сохранить вид таблицы на устройстве');}
  }
  async function load(version){
    const seq=++request;
    const columns=layout.keys.filter(key=>feedColumn(key)[3]).sort();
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
      case 'phase':return phases[recordFor(row)?.phase];
      case 'profit':return recordFor(row)?.forecast?.profit_kopecks;
      case 'roi':return recordFor(row)?.forecast?.roi;
      case 'lowest_on_page':if(row.offer_count===0)return null;
    }
    return feedColumn(key)[3]?extras[row.id]?.[key]:row[key];
  }
  function cellClass(key){
    const type=feedColumn(key)[2];
    if(type==='money'||type==='number')return 'feed-numeric feed-'+type;
    return key.startsWith('field:')||key==='title'?'':'feed-'+key;
  }
  function header(key){
    const [label]=feedColumn(key),active=layout.sort===key;
    const th=el('th',{scope:'col',class:cellClass(key)});
    if(active)th.setAttribute('aria-sort',layout.desc?'descending':'ascending');
    const desc=active?!layout.desc:['max_sum','published','profit','roi'].includes(key);
    const control=button('',()=>{
      save({...layout,sort:key,desc});
      redraw();
    },'feed-sort');
    control.title=label+' · '+(desc?'По убыванию':'По возрастанию');
    control.append(el('span',{},label),el('span',{'aria-hidden':true},(active?layout.desc:desc)?'↓':'↑'));
    th.append(control);
    return th;
  }
  function cell(row,key,opener,now){
    const td=el('td',{class:cellClass(key)}),v=value(row,key);
    if(key==='phase'){
      td.append(button(v||'Исследовать',()=>act(row),v?'btn tracked':'btn'));
      return td;
    }
    const type=feedColumn(key)[2];
    const amount=type==='money'?feedNumber(v):null;
    const text=v==null||v===''?'—':type==='time'?local(at(v),true).replace(',',''):
      amount!=null?money(key==='profit'?amount/100:amount):key==='roi'?v.toLocaleString('ru-RU',{maximumFractionDigits:1})+'%':String(v);
    if(opener){
      const b=button(text,()=>drawer.show(row,recordFor(row)),'feed-title');
      b.dataset.id=row.id;
      b.setAttribute('aria-controls','registry-drawer');
      b.setAttribute('aria-expanded',String(drawer.id()===row.id));
      if(key!=='title')b.setAttribute('aria-label',text+' · Открыть закупку № '+row.number);
      td.append(b);
    }else td.append(text);
    if(key==='deadline'&&v){
      const left=Math.ceil((at(v)-now)/60000);
      td.append(el('div',{class:left<180?'urgent':'feed-sub'},left<60?left+' мин':
        left<1440?Math.floor(left/60)+' ч '+left%60+' мин':Math.floor(left/1440)+' дн.'));
    }
    return td;
  }
  function render(rows,limit,now){
    const {keys,sort,desc}=layout;
    feedSort(rows,sort,desc,value);
    const table=el('table',{class:'feed-table','aria-label':'Активные закупки'});
    const cols=el('colgroup',{}),headers=el('tr',{}),tbody=el('tbody',{});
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
        if(!event.target.closest('button')&&!window.getSelection()?.toString())drawer.show(row,recordFor(row));
      };
      tbody.append(draggablePurchase(tr,{id:row.id,title:row.title,from_feed:true}));
    }
    table.append(cols,el('thead',{},headers),tbody);
    container.append(table);
  }
  async function edit(){
    open('Столбцы таблицы');
    let draft={...layout,keys:[...layout.keys]};
    const shown=el('div',{class:'feed-options'});
    const available=el('div',{class:'feed-options'});
    const filter=el('input',{type:'search',placeholder:'Найти столбец','aria-label':'Найти столбец'});
    const count=el('span',{});
    const notice=el('small',{role:'status'},'Читаем поля из карточек…');
    const catalog=new Set([...Object.keys(feedColumns),...layout.keys]);
    const reset=button('По умолчанию',()=>{draft=feedLayout();filter.value='';paint();});
    const confirm=button('Применить',()=>{
      save(draft);
      dialog.close();
      apply();
    },'do');
    const picker=el('div',{class:'feed-picker'},
      el('div',{class:'feed-panes'},
        el('section',{},el('h4',{},'В таблице ',count),shown),
        el('section',{},el('h4',{},'Доступные столбцы'),filter,available,notice)),
      el('div',{class:'feed-footer'},reset,button('Отмена',()=>dialog.close()),confirm));
    body.append(picker);
    function paintAvailable(){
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
        },'feed-add');
        add.append(el('span',{'aria-hidden':true},'+'),el('span',{},label));
        add.setAttribute('aria-label','Добавить столбец «'+label+'»');
        available.append(add);
      }
      if(!matches.length)available.append(el('p',{},query?'Совпадений нет':'Все столбцы добавлены'));
    }
    function paint(){
      const keys=draft.keys;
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
            shown.children[i+offset]?.scrollIntoView({block:'nearest'});
          });
          b.disabled=disabled;
          b.title=hint+' «'+label+'»';
          b.setAttribute('aria-label',b.title);
          return b;
        }
        shown.append(el('div',{class:'feed-option'},el('span',{title:label},label),
          action('↑','Выше',i===0,-1),action('↓','Ниже',i===keys.length-1,1),
          action('×','Скрыть',last&&key!=='phase',0)));
      });
      paintAvailable();
    }
    filter.oninput=paintAvailable;
    paint();
    try{
      const {fields}=await call('registry_columns',{columns:[]});
      if(!picker.isConnected||!dialog.open)return;
      for(const key of fields)if(feedColumn(key))catalog.add(key);
      notice.remove();paintAvailable();
    }catch{notice.textContent='Не удалось прочитать дополнительные поля карточек.';}
  }
  return {load,render,edit};
}
