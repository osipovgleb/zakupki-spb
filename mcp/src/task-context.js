// Preserve the original note. Older agent tasks put the action, diagnostics
// and the full calculation in one paragraph.
function taskHeadline(n){
  if(!n.task_key&&!n.key)return n.text;
  const text=n.text.trim();
  if(!n.reason&&/^(?:Удалось ли|До\s)[^?!\n]{0,80}оформ[а-яё]+[^.!?\n]{0,48}\sотказ\s/iu.test(text)){
    return n.archived||n.state==='done'||n.state==='cancelled'?'Вопрос об отказе от участия':'Проверьте расчёт и решите, отказываться ли от участия';
  }
  return text.split(/\n|(?<=[.!?])\s+(?=[А-ЯЁA-Z])/u)[0]||text;
}
function studyContributors(r){
  const history=r.history||[],delegated=new Map(),people=new Map();
  for(const entry of history){
    if(entry.delegate_to&&!delegated.has(entry.delegate_to))delegated.set(entry.delegate_to,entry);
    const name=entry.actor?.kind==='agent'&&entry.actor.name;
    if(name&&!people.has(name))people.set(name,{name,role:'Вёл исследование',at:entry.recorded_at});
  }
  for(const [name,entry] of delegated){
    const role=entry.phase==='pricing'?'Поручен поиск цен':'Передано поручение';
    people.set(name,{name,role,at:entry.recorded_at,assignment:entry.next_action});
  }
  for(const step of r.specialists||[]){
    const assignment=delegated.get(step.name);
    if(Date.parse(assignment?.recorded_at)>Date.parse(step.recorded_at))continue;
    const role=assignment?.phase==='pricing'?'Поиск цен':'Проверка';
    const action={started:'получил задание',replied:'ответил в чате',returned:'передал результат',failed:'не завершил проверку'}[step.status];
    if(!action)continue;
    people.set(step.name,{name:step.name,role:role+' · '+action,at:step.recorded_at,thread:step.thread,assignment:assignment?.next_action});
  }
  return [...people.values()];
}
function contributionList(r,portrait,openChat){
  const list=el('div',{class:'study-contributors'});
  for(const {name,role,at,assignment,thread} of studyContributors(r)){
    const label=el('div',{class:'study-who'},portrait(name),el('strong',{},name),
      el('span',{},role),at?el('time',{},ZakazLocale.fullTime(at)):null);
    const person=assignment?el('details',{},el('summary',{},label),el('p',{},assignment)):label;
    if(thread&&openChat){
      const chat=el('button',{class:'team-link',type:'button',onclick:()=>openChat(thread),'aria-label':'Открыть чат с участием агента «'+name+'»'},'Чат →');
      list.append(el('div',{class:'study-person'},person,chat));
    }else list.append(person);
  }
  return list;
}
function taskEstimate(r){
  const e=r.estimate;
  if(e?.bid_kopecks==null||e.cost_kopecks==null)return null;
  const net=e.bid_kopecks-e.cost_kopecks;
  const complete=e.overhead_included&&e.total===e.priced;
  const item=(label,amount,cls='')=>el('div',{class:cls},el('dt',{},label),el('dd',{},purchaseMoney(amount)));
  return el('dl',{class:'task-estimate'},
    item('Цена заявки',e.bid_kopecks),item(complete?'Расходы':'Учтено расходов',e.cost_kopecks),
    item(!complete?'Разница пока':net<0?'Прогноз убытка':'Прогноз прибыли',complete?Math.abs(net):net,net<0?'negative':''));
}
function taskContext(n,{call,brief,openTender,warning}){
  const id=n.tender_id;
  const closed=n.archived||n.state==='done';
  const author=n.actor?.kind==='agent'&&n.actor.name;
  const status=n.archived?'В архиве · действий не требуется':n.state==='done'?'Выполнено':n.blocking?'Агент ждёт ответа':'Ваше действие';
  const heading=taskHeadline(n);
  const box=el('section',{class:'note-context'},
    el('small',{},[status,author&&'Задачу создал '+author,!closed&&n.reminder&&'До '+ZakazLocale.fullTime(n.reminder+':00+03:00')].filter(Boolean).join(' · ')),
    el('h3',{},heading),n.reason?el('p',{},n.reason):null);
  const info=el('div',{class:'note-context-result'});
  const link=(label,tab,cls='btn')=>el('button',{type:'button',class:cls,onclick:()=>openTender(id,tab).catch(warning)},label);
  const nav=el('div',{class:'team-line'},link('Открыть тендер','card','btn primary'));
  box.append(info,nav);
  if(n.archived||heading!==n.text.trim())box.append(el('details',{class:'note-original'},el('summary',{},'Исходный текст задачи'),el('p',{},n.text)));
  call('research_get',{id}).then(r=>{
    if(!box.isConnected)return;
    const lines=(r.related_purchases||[]).filter(c=>c.plan&&c.plan.status!=='removed');
    const quoted=lines.filter(c=>c.price_kopecks!=null).length;
    const title=el('div',{class:'note-tender'},'Тендер № '+(r.number||id)+' · '+r.title);
    info.append(title);
    const estimate=taskEstimate(r);
    if(estimate)info.append(estimate);
    const contributors=contributionList(r,brief.portrait,brief.openTaskChat&&
      (thread=>openTender(id,'chat',thread).catch(warning)));
    if(contributors.childElementCount)info.append(el('h4',{},'Кто работал над тендером'),contributors);
    if(lines.length)nav.append(link('Цены · '+quoted+' из '+lines.length,'purchases'));
    if(brief.openTaskChat&&contributors.childElementCount&&!contributors.querySelector('button')&&r.links?.some(l=>l.task))nav.append(link('Чат с агентами','chat'));
  }).catch(e=>{if(box.isConnected)info.textContent=e.message||String(e);});
  return box;
}
