// Keep the original Kanzo objects (including order, comments and priorities).
// Routing can attach multiple tasks to the same journal. Only the main one
// belongs on the pinned board, but each project's own task can open the journal.
function researchIndex(records){
  const byTask=new Map(), primary=new Map();
  for(const record of records){
    for(const link of record.links){
      byTask.set(link.task,record);
      if(link.project==='zakupki')primary.set(link.task,record);
    }
  }
  return {byTask,primary};
}

function researchTasks(tasks,index,profile,phase){
  return tasks.filter(t=>{
    const r=index.primary.get(t.id);
    return r&&(!profile||r.profile===profile)&&(!phase||r.phase===phase);
  });
}

// The default board is a projection, so deleting a Kanzo project cannot delete it.
const workColumns={draft:'Черновик',working:'В работе',question:'Вопрос',ready:'Готовое решение',error:'Ошибка',pass:'Не участвуем'};
function workItems({tasks,links,moves,research,chats}){
  const items=new Map(), byTask=new Map(links.map(l=>[l.task,l]));
  const decisions=new Map(moves.map(m=>[m.key,m]));
  const purchase=r=>'purchase:'+r.profile+':'+r.id;
  function item(task,thread){
    const link=byTask.get(task);
    const key=link?purchase(link):task?'task:'+task:'chat:'+thread;
    if(!items.has(key))items.set(key,{key,task,profile:link?.profile,id:link?.id});
    return items.get(key);
  }
  for(const r of research){
    const primary=r.links.find(l=>l.project==='zakupki')?.task;
    items.set(purchase(r),{key:purchase(r),id:r.id,profile:r.profile,task:primary,research:r,title:r.title});
  }
  for(const t of tasks){
    const row=item(t.id);
    if(!row.kanzo||byTask.get(t.id)?.project==='zakupki'){
      row.kanzo=t;
      row.title=row.research?.title||t.title;
      row.task=t.id;
    }
  }
  // Most recent chat first. An active turn always takes priority over older results.
  for(const chat of chats){
    const row=item(chat.task,chat.thread);
    if(!row.chat||(chat.phase==='working'&&row.chat.phase!=='working'))row.chat=chat;
  }
  for(const row of items.values()){
    const {research:r,kanzo:t,chat}=row;
    row.title ||= chat?.subject||'Задача №'+row.task;
    const phase=chat?.phase;
    let status=({doing:'working',review:'question',done:'ready'})[t?.status]||'draft';
    if(r)status=r.phase==='ready'?'ready':r.phase==='queued'?'draft':'working';
    if(phase)status=phase==='ready'&&r&&r.phase!=='ready'?'question':phase;
    const move=decisions.get(row.key);
    row.revision=move?.revision||0;
    row.manual=!!move&&move.state!=='auto'&&(move.state==='pass'||!chat||move.changed>=chat.updated_at);
    row.state=row.manual?move.state:status;
  }
  return Array.from(items.values());
}
