// A chat reply, a journal entry and the purchase decision are independent.
function researchExcerpt(record){
  if(record.comment||record.phase==='queued')return '';
  const line=record.note?.trim().split('\n',1)[0].replace(/^#{1,6}\s+/,'').replaceAll('**','')||'';
  const first=line.match(/^.{8,160}?[.!?](?=\s|$)/u)?.[0]||line;
  return first.length>160?first.slice(0,157).trimEnd()+'…':first;
}

function researchFacts(r){
  const rows=[];
  if(r.purchase_revision){
    const change=r.purchase_revision===1?'Без правок после создания':'Версия '+r.purchase_revision;
    rows.push(['Карточка',change+' · '+(r.has_decision?'решение записано':'решение не записано')]);
  }
  const e=r.estimate;
  rows.push(['Смета',!e?'Не заполнена':('Оценено '+e.priced+' из '+e.total+
    (e.overhead_included?' · накладные учтены':' · без накладных расходов'))]);
  return rows;
}

function renderResearchSummary(node,r,phase,activity,facts,stage){
  const signature=r?JSON.stringify([r.id,r.revision,r.purchase_revision,r.has_decision,r.in_research,stage,activity,facts]):'';
  if(node.dataset.version===signature)return;
  node.dataset.version=signature;
  node.hidden=!r;
  node.replaceChildren();
  if(!r)return;
  if(facts)node.append(el('div',{class:'study-source'},facts));
  const title=r.comment?'Ваш комментарий':'Журнал';
  const excerpt=researchExcerpt(r);
  node.append(el('div',{class:'study-kicker'},!r.in_research&&stage?'Статус тендера · '+stage:title+' · '+phase));
  if(activity)node.append(el('div',{class:'study-activity'},activity));
  if(excerpt)node.append(el('strong',{},excerpt));
  if(r.phase!=='queued'){
    node.append(el('dl',{},...researchFacts(r).map(([label,text])=>[el('dt',{},label),el('dd',{},text)])));
  }
}
