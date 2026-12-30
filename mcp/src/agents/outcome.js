// A chat reply, a journal entry and the purchase decision are independent.
function historyAuthor(actor){
  switch(actor?.kind){
    case 'ui':return 'Пользователь';
    case 'agent':return actor.name?'Агент «'+actor.name+'»':'Агент';
    case 'mcp':return 'Клиент MCP';
    case 'system':return 'Приложение';
    default:return 'Автор неизвестен';
  }
}

function purchaseChange(change,stageTitle){
  const before=change.previous_stage;
  const stage=stageTitle(change.stage);
  const event=change.revision===1?'Создание · '+stage:
    before&&before!==change.stage?stageTitle(before)+' → '+stage:'Правка · '+stage;
  return [event,historyAuthor(change.actor),globalThis.ZakazLocale.fullTime(change.recorded_at)].join(' · ');
}

function researchExcerpt(record){
  if(record.comment||record.phase==='queued')return '';
  const line=record.note?.trim().split('\n',1)[0].replace(/^#{1,6}\s+/,'').replaceAll('**','')||'';
  const first=line.match(/^.{8,160}?[.!?](?=\s|$)/u)?.[0]||line;
  // The former default prompt required this exact phrase. Leave the journal intact.
  if(first==='Не участвовать на текущих условиях.')return 'Пока не советую участвовать.';
  return first.length>160?first.slice(0,157).trimEnd()+'…':first;
}

function researchFacts(r){
  const rows=[];
  if(r.purchase_revision){
    const change=r.purchase_revision===1?'Без правок после создания':'Версия '+r.purchase_revision;
    const decision=r.purchase_stage==='skipped'?'пропускаем':r.has_decision?'решение записано':'решение не записано';
    rows.push(['Карточка',change+' · '+decision]);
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
  const status=!r.in_research&&stage?stage:phase;
  node.append(el('div',{class:'study-kicker'},[status,activity].filter(Boolean).join(' · ')));
  const excerpt=researchExcerpt(r);
  if(excerpt)node.append(el('strong',{},excerpt));
}
