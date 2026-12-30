// One research_get snapshot supplies both the task links and the purchase plan.
function tenderTasks(r,open,add){
  const tasks=r.personal_tasks||[];
  const list=el('div',{class:'tender-tasks'});
  const finished=t=>!!t.archived||['done','cancelled'].includes(t.state);
  const pending=tasks.filter(t=>!finished(t));
  const rest=tasks.filter(finished);
  const row=t=>{
    const meta=[t.archived?'Архив':personalStates[t.state],!finished(t)&&t.blocking?'Нужен ответ':'',
      !finished(t)&&t.priority==='high'?'Важно':'',t.reminder&&t.reminder.replace('T',' ')+' МСК'].filter(Boolean);
    return el('button',{type:'button',class:'tender-task',onclick:()=>open(t.note)},
      el('span',{},el('strong',{},taskHeadline(t)),el('small',{},meta.join(' · '))),
      el('span',{'aria-hidden':'true'},'Открыть'));
  };
  list.append(el('div',{class:'tender-toolbar'},el('strong',{},'Открытые задачи · '+pending.length),
    !r.archived?el('button',{type:'button',class:'btn',onclick:()=>add(r)},'Добавить задачу'):null));
  if(!tasks.length)list.append(el('p',{class:'team-sub'},'К этому тендеру пока нет задач.'));
  list.append(...pending.map(row));
  if(rest.length)list.append(el('h4',{},'Завершённые и архивные · '+rest.length),...rest.map(row));
  return list;
}

function tenderSourceId(r){
  return r.source_key?.match(/^estore:(\d+)$/)?.[1]||r.tender?.id||(/^\d+$/.test(r.id)?r.id:null);
}
function sourceDocumentRow(file,link){
  const saved=Number.isSafeInteger(file.local_id)&&file.local_id>0;
  const name=file.name||file.title||'Документ';
  const title=link(name,saved?location.origin+'/registry/files/'+file.local_id:file.url);
  const status=saved?'Локальная копия':file.error||'Только в реестре';
  const tender=file.tender_title?['Тендер № '+(file.number||file.id),file.card,file.tender_title].filter(Boolean).join(' · '):'';
  const meta=[file.title!==name&&file.title,Number.isFinite(file.size_bytes)&&ZakazDocuments.size(file.size_bytes),status];
  return el('div',{class:'tender-document'},el('div',{},title||name,
    tender?el('small',{},tender):null,el('small',{},meta.filter(Boolean).join(' · '))),
    saved?link('Оригинал',file.url):null);
}
function tenderDocuments(r,{call,link,button}){
  const id=tenderSourceId(r);
  const node=el('section',{class:'tender-documents'});
  let busy=false;
  async function load(manual=false){
    if(busy||!id)return;
    busy=true;
    node.replaceChildren(el('p',{role:'status'},manual?'Проверяем реестр…':'Ищем документы…'));
    try{
      const data=await call(manual?'detail_refresh':'detail_cached',{id});
      if((data.id&&String(data.id)!==String(id))||
         (r.number&&data.detail?.number&&r.number!==data.detail.number))throw new Error('Номер тендера не совпадает с данными реестра.');
      const files=data.detail?.files||[];
      node.replaceChildren(el('div',{class:'tender-toolbar'},
        el('strong',{},'Документы заказчика · '+files.length),
        !data.excluded?button('Обновить из реестра',()=>load(true)):null));
      if(data.warning)node.append(el('p',{class:'urgent'},data.warning));
      if(!files.length)node.append(el('p',{class:'team-sub'},data.detail?'В последнем снимке реестра нет файлов.':'Файлы ещё не загружены.'));
      for(const file of files)node.append(sourceDocumentRow(file,link));
    }catch(e){
      node.replaceChildren(el('p',{role:'status'},'Не удалось загрузить документы. '+(e.message||e)),
        button('Повторить',()=>load()));
    }finally{
      busy=false;
      const source=link('Тендер в реестре',r.tender?.detail_url||r.url);
      if(source)node.append(source);
    }
  }
  return {node,load:()=>load()};
}

function planRows(items,missing){
  const number=item=>/^\d+$/.test(item.plan?.line)?Number(item.plan.line):Infinity;
  return items.filter(item=>!missing||item.price_kopecks==null).sort((a,b)=>number(a)-number(b));
}
function planTotal(priced){
  const total=priced.reduce((sum,item)=>sum+BigInt(item.price_kopecks),0n);
  return (total/100n).toLocaleString('ru-RU')+','+String(total%100n).padStart(2,'0')+' ₽';
}
function tenderPlan(items,{inspect,remove,link,stageTitle,missing,onFilter}){
  const priced=items.filter(item=>Number.isSafeInteger(item.price_kopecks));
  const count=items.length-priced.length;
  const box=el('div',{class:'tender-plan'});
  if(!items.length){
    box.append(el('p',{class:'team-sub'},'Позиции пока не добавлены.'));
    return box;
  }
  const filter=el('button',{class:'btn',type:'button'});
  const table=el('div',{class:'plan-table'});
  const caption='С ценой '+priced.length+' из '+items.length+(priced.length?' · '+planTotal(priced):'');
  box.append(el('div',{class:'tender-toolbar'},el('strong',{},caption),filter),table);
  function render(){
    filter.hidden=count===0;
    filter.textContent=missing?'Показать все':'Без цены · '+count;
    filter.setAttribute('aria-pressed',String(missing));
    table.replaceChildren(el('div',{class:'plan-row plan-heading'},
      ...['Позиция','Количество','Цена за ед.','Сумма','Поставщик'].map(text=>el('span',{},text))));
    for(const item of planRows(items,missing)){
      const p=item.plan||item.product||{};
      const status=item.archived?'Архив':item.plan?orderStates[p.status]:stageTitle(item.stage);
      const title=el('button',{type:'button',class:'plan-title',onclick:()=>inspect(item)},
        /^\d+$/.test(p.line)?el('small',{},Number(p.line)+'. '):null,item.title);
      title.title='Открыть закупку · '+item.title;
      const offer=purchaseSource(item).offer;
      const seller=offer&&link(p.supplier||'Источник',offer);
      const qty=[p.quantity,p.unit].filter(Boolean).join(' ');
      const noPrice=item.price_kopecks==null&&p.unit_kopecks==null;
      const price=value=>value==null?'—':purchaseMoney(value);
      const line=el('div',{class:'plan-row'+(noPrice?' plan-unpriced':'')},el('div',{},title,
        status&&status!=='План'?el('small',{},status):null),
        el('span',{class:'plan-qty'},qty||'—'),
        el('span',{class:'plan-money'},noPrice?'Без цены':price(p.unit_kopecks)),
        el('span',{class:'plan-money plan-sum'},noPrice?'':price(item.price_kopecks)),
        el('span',{class:'plan-seller'},seller||p.supplier||''),!item.plan&&remove?remove(item):null);
      line.onclick=e=>{if(!e.target.closest('a,button')&&!window.getSelection()?.toString())inspect(item);};
      table.append(line);
    }
  }
  missing=!!missing&&count>0;
  filter.onclick=()=>{missing=!missing;onFilter(missing);render();};
  render();
  return box;
}

function briefLine(text,limit=170){
  const plain=(text||'').replace(/\[([^\]]+)\]\(https?:\/\/[^\s)]+\)/gu,'$1')
    .replace(/https?:\/\/\S+/gu,'').replace(/\*\*|^#+\s*/gu,'').trim();
  // Older progress updates often start with the date already shown in the heading.
  const clean=plain.replace(/^\d{2}\.\d{2}\.\d{4}(?:\.|, задача №\d+\.)\s+(?=\S)/u,'').split('\n',1)[0];
  const first=clean.match(/^.{10,}?[.!?](?=\s+[А-ЯЁA-Z]|$)/u)?.[0]||clean;
  return first.length<=limit?first:first.slice(0,limit-1).replace(/\s+\S*$/u,'')+'…';
}
function partialCost(e){
  const count=e.total-e.priced;
  const cost='В расчёт уже вошло '+purchaseMoney(e.cost_kopecks)+'.';
  if(count>0){
    const missing=count===1?'Не хватает цены по одной позиции.':'Без цены осталось '+count+' из '+e.total+' позиций.';
    return cost+' '+missing+' Прибыль пока посчитать нельзя.';
  }
  return cost+(e.overhead_included?'':' Чтобы посчитать прибыль, нужно учесть остальные расходы.');
}

// Keep short explanations and links intact. Older reports can fill several screens.
function studyPoint(text,items){
  if(!text?.trim())return null;
  const point=text.trim().length<=260?text.trim():briefLine(text,260);
  if(!point)return null;
  const line=point.match(/^В (?:строке|позиции) №?\s*(\d+)\b/iu);
  const matches=line&&items?.filter(c=>!c.archived&&Number(c.plan?.line)===Number(line[1]));
  const name=matches?.length===1?matches[0].title:null;
  return el('div',{class:'study-point'},name?el('strong',{},name):null,journalNote(point));
}

function renderTenderBrief(node,r,tabs,link,report,history){
  const links=el('div',{class:'tender-links'});
  const source=link('Тендер в реестре',r.tender?.detail_url||r.url);
  const offers=link('Оферты',r.tender?.offers_url);
  const action=(label,onclick)=>el('button',{type:'button',class:'team-link',onclick},label);
  const pending=r.personal_tasks.filter(t=>!t.archived&&!['cancelled','done'].includes(t.state));
  node.replaceChildren();
  const e=r.estimate;
  if(e?.bid_kopecks!=null&&e.cost_kopecks!=null){
    if(r.forecast?.profit_kopecks!=null)node.append(taskEstimate(r));
    else node.append(el('p',{class:'study-cost'},partialCost(e)));
  }
  const risk=studyPoint(r.risks,r.related_purchases);
  if(risk)node.append(risk);
  if(!r.archived){
    // Earlier agents often repeated the verdict and an internal task before the actual condition.
    const reconsider=/^(?:Не подавать оферту|Оферту не подавать)\./u.test(r.next_action)&&r.next_action.match(/(?:^|[.!?]\s+)(Пересмотр(?:еть)?\s+[^\n]+)/u);
    const next=studyPoint(reconsider?.[1]||r.next_action,r.related_purchases);
    if(next)node.append(next);
    if(pending.length)links.append(action(pending.length===1?'Открыть задачу':'Открыть задачи · '+pending.length,tabs.showTasks));
  }
  if(r.related_purchases?.length)links.append(action('Проверить цены',tabs.showPurchases));
  if(r.note||r.risks||r.next_action||e)links.append(action('Весь отчёт',report));
  links.append(action('История',history));
  if(source)links.append(source);
  if(offers)links.append(offers);
  node.append(links);
}
