// The drawer reads local snapshots. Only the explicit check goes to the registry.
function installRegistryDrawer({call,root,container,button,link,money,at,local,save,research}){
  const heading=el('strong',{id:'registry-heading'});
  const message=el('div',{role:'status',class:'registry-message'});
  const content=el('div',{class:'registry-content'});
  const scroll=el('div',{class:'registry-scroll',tabindex:0},message,content);
  const footer=el('div',{class:'registry-actions'});
  const check=button('Проверить изменения',()=>read(true));
  const dismiss=button('',()=>close(true),'ghost');
  dismiss.append(icon('close'));
  dismiss.setAttribute('aria-label','Закрыть закупку');
  const drawer=el('section',{id:'registry-drawer',class:'panel','aria-labelledby':heading.id,inert:true},
    el('div',{class:'top'},heading,el('span',{class:'spacer'}),check,dismiss),scroll,footer);
  root.append(drawer);
  let row=null,request=0,loading=false,previous='';
  const note=s=>el('div',{class:'registry-note'},s);
  const block=(title,...nodes)=>el('section',{},el('h3',{},title),...nodes);
  const fold=(title,...nodes)=>el('details',{},el('summary',{},title),...nodes);
  const fields=list=>el('dl',{},...list.filter(f=>f.value).map(f=>[el('dt',{},f.label),el('dd',{},f.value)]));
  const time=s=>new Date(s).toLocaleString('ru-RU',{timeZone:'Europe/Moscow',day:'2-digit',month:'2-digit',year:'numeric',hour:'2-digit',minute:'2-digit'})+' МСК';
  function mark(id){
    for(const b of container.querySelectorAll('.feed-title'))b.setAttribute('aria-expanded',String(b.dataset.id===id));
  }
  function close(restore=false){
    if(!row)return;
    const selected=container.querySelector('.feed-title[aria-expanded=true]');
    row=null;request++;loading=false;
    drawer.classList.remove('shown');drawer.inert=true;
    root.classList.remove('reading-purchase');mark(null);
    if(restore)selected?.focus();
  }
  function show(item,record){
    row=item;previous='';loading=false;
    heading.textContent='Закупка № '+item.number;
    message.textContent='Читаем локальную копию…';
    content.replaceChildren(summary(item));
    footer.replaceChildren(button(record?'Открыть исследование':'Исследовать',()=>research(item),'btn primary'),
      button('Сохранить на доску',()=>save(item)),link('В реестре ↗',item.detail_url));
    drawer.inert=false;drawer.classList.add('shown');root.classList.add('reading-purchase');
    mark(item.id);scroll.scrollTop=0;dismiss.focus({preventScroll:true});
    container.querySelector('.feed-title[aria-expanded=true]')?.scrollIntoView({block:'nearest'});
    read(false);
  }
  function summary(d){
    return el('div',{class:'registry-summary'},el('h2',{},d.title),note(row.customer),
      el('div',{class:'registry-price'},el('strong',{},(d.items?.some(i=>i.sum===null)?'Лимит ':'')+money(d.max_sum)),d.status),
      note('До '+time(at(d.deadline))+' · Оферт в ленте '+(row.offer_count??'—')),
      d.description&&d.description.trim()!==d.title.trim()?el('p',{},d.description):null);
  }
  function itemLine(item){
    const codes=[['ОКПД2',item.okpd2],['КТРУ',item.ktru],['ККН',item.kkn],['МНН',item.mnn]]
      .filter(([,v])=>v).map(([label,value])=>({label,value}));
    const specs=[...item.characteristics,item.requirements].filter(Boolean);
    return el('li',{},el('div',{class:'registry-line'},el('span',{},item.name),item.sum!=null?el('strong',{},money(item.sum)):null),
      note(item.sum==null?'Количество не определено · '+money(item.unit_price)+' за '+item.unit:item.quantity+' '+item.unit+' × '+money(item.unit_price)),
      item.restrictions.length?el('div',{class:'urgent'},'Национальный режим · '+item.restrictions.join(' ')):null,
      codes.length||specs.length?fold(specs.length?'Характеристики и коды':'Коды позиции',
        ...specs.map(s=>el('p',{},s)),fields(codes)):null);
  }
  function documentLine(file){
    const saved=Number.isSafeInteger(file.local_id);
    const status=saved?Math.ceil(file.size_bytes/1024).toLocaleString('ru-RU')+' КБ · Сохранён':file.error||'В очереди на загрузку';
    return el('li',{},saved?link(file.name,location.origin+'/registry/files/'+file.local_id):el('span',{},file.name),
      note([file.title,status].filter(Boolean).join(' · ')),!saved?link('Оригинал ↗',file.url):null);
  }
  function render(data){
    const d=data.detail;
    const parts=[summary(d||row)];
    if(d&&['status','deadline','max_sum'].some(key=>d[key]!==row[key]))
      parts.push(el('p',{class:'urgent'},'Статус, срок или сумма в карточке отличаются от ленты. Сверьте время обновления.'));
    if(d){
      const delivery=fields([{label:'Место поставки',value:d.delivery_place},{label:'Срок поставки',value:d.delivery_period},
        {label:'Исполнение контракта',value:d.contract_deadline}]);
      if(delivery.childElementCount)parts.push(delivery);
      if(d.items.some(i=>i.sum===null)){
        parts.push(block('Как определяется объём',note('В реестре указаны цены за единицу. Состав услуги и плановое количество могут быть в ТЗ, спецификации или расчёте цены. Условия заказа и приёмки смотрите в проекте контракта.')));
      }
      const items=el('ol',{},...d.items.map(itemLine));
      if(d.items.length>5){
        const rest=Array.from(items.children).slice(5);
        parts.push(block('Состав закупки · '+d.items.length,items,
          fold('Ещё '+rest.length+' позиций',el('ol',{start:6},...rest))));
      }else parts.push(block('Состав закупки · '+d.items.length,items));
      if(d.files.length)parts.push(block('Документы · '+d.files.length,el('ul',{},...d.files.map(documentLine))));
      for(const section of d.sections||[])parts.push(fold(section.title,fields(section.fields)));
    }
    const bids=data.offers;
    if(bids){
      const changed=bids.offers_on_page!==row.offer_count;
      const label='Оферты · '+bids.offers_on_page+(bids.lowest_on_page?' · от '+money(bids.lowest_on_page):'');
      if(changed)parts.push(note('На странице оферт '+bids.offers_on_page+', в ленте '+(row.offer_count??'число неизвестно')+'.'));
      const offers=bids.offers.map(o=>fold(money(o.price)+' · '+local(at(o.submitted),true),
        ...o.items.map(i=>el('p',{},i.item+' · '+i.product+' · '+i.quantity+' · '+money(i.sum_with_vat)))));
      parts.push(fold(label,note('Проверено '+time(data.sync?.offers?.checked_at||bids.observed_at)),...offers));
    }
    if(data.sync?.offers?.pending)parts.push(note(data.sync.offers.error||'Оферты загружаются в фоне.'));
    const opened=Array.from(content.querySelectorAll('details'),n=>n.open);
    content.replaceChildren(...parts);
    content.querySelectorAll('details').forEach((node,i)=>node.open=!!opened[i]);
  }
  async function read(manual){
    if(!row||loading)return;
    const seq=++request;
    loading=true;check.disabled=true;
    if(manual){check.textContent='Проверяем…';message.textContent='Сверяем с реестром…';}
    try{
      const data=await call(manual?'detail_refresh':'detail_cached',{id:row.id});
      if(seq!==request)return;
      if(data.id!==row.id||data.detail&&data.detail.number!==row.number)throw new Error('Номер закупки не совпадает с лентой.');
      const sync=data.sync?.detail;
      const hash=JSON.stringify([data.detail?.revision,data.offers?.revision,data.sync,data.detail?.files]);
      if(!manual&&hash===previous)return;
      const text=[];
      if(sync?.checked_at)text.push('Проверено '+time(sync.checked_at));
      if(sync?.error)text.push(sync.error+' Повторим автоматически.');
      else if(!sync?.checked_at)text.push('Полная карточка в очереди. Данные появятся автоматически.');
      if(manual)text.push(data.changes.length?'Обновлено · '+data.changes.join(', '):data.warning?'Сведения о закупке без изменений':'Изменений нет');
      if(data.warning)text.push(data.warning);
      message.textContent=text.join(' · ');
      render(data);previous=hash;
    }catch(e){
      if(seq===request)message.textContent=(manual?'Не удалось проверить изменения. ':'Не удалось прочитать копию. ')+e.message;
    }finally{
      if(seq===request){loading=false;check.disabled=false;check.textContent='Проверить изменения';}
    }
  }
  return {id:()=>row?.id,show,close,poll:()=>read(false)};
}
