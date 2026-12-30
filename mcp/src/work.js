// Only accept drags originating from a purchase in this window. No profile
// or purchase data is written to the system drag pasteboard.
const purchaseSources=new WeakMap();
function draggablePurchase(node,source){
  node.draggable=true;
  purchaseSources.set(node,source);
  return node;
}

function installPurchaseDrop(nav,labButton,state,drop){
  let dragSource=null,dropTarget=null;
  function highlight(target){
    if(dropTarget===target)return;
    dropTarget?.classList.remove('purchase-target');
    dropTarget=target;
    target?.classList.add('purchase-target');
  }
  function finishDrag(){
    dragSource=null;
    highlight(null);
    nav.classList.remove('accepts-purchase');
  }
  nav.ownerDocument.addEventListener('dragstart',event=>{
    finishDrag();
    const source=purchaseSources.get(event.target);
    if(!source||event.defaultPrevented||state.group||state.on!=='local')return;
    dragSource=source;
    nav.classList.add('accepts-purchase');
    event.dataTransfer.effectAllowed='copyMove';
    if(!event.dataTransfer.types.includes('text/plain'))event.dataTransfer.setData('text/plain','Закупка');
  });
  nav.ownerDocument.addEventListener('dragend',finishDrag,true);
  function dropBoard(event){
    if(!dragSource||state.on!=='local')return null;
    if(labButton.contains(event.target))return labButton;
    const node=event.target.closest('.item[data-slug]');
    return node&&state.board?.projects.some(p=>p.slug===node.dataset.slug)?node:null;
  }
  nav.addEventListener('dragover',event=>{
    const target=dropBoard(event);
    highlight(target);
    if(!target)return;
    event.preventDefault();
    event.dataTransfer.dropEffect='copy';
  });
  nav.addEventListener('dragleave',event=>{
    if(!nav.contains(event.relatedTarget))highlight(null);
  });
  nav.addEventListener('drop',event=>{
    const target=dropBoard(event);
    if(!target)return;
    event.preventDefault();
    const source=dragSource;
    finishDrag();
    const destination=target===labButton?{research:true,name:'Исследования'}:
      {project:target.dataset.slug,name:target.querySelector('.name').textContent};
    drop(source,destination);
  });
  return ()=>Boolean(dragSource);
}

async function placePurchase(call,source,destination){
  if(source.task&&!source.id){
    const {card}=await call('task_context',{task:source.task});
    if(!card)throw new Error('У задачи нет связанной закупки');
    source=card;
  }
  const key={profile:source.profile,id:source.id};
  const input=source.from_feed?{...key,from_feed:true}:key;
  if(destination.research)return call('research_enqueue',input);
  if(!destination.project)throw new Error('Выберите доску');
  if(source.from_feed){
    const saved=await call('feed_save',input);
    if(saved.kanzo_warning)throw new Error(saved.kanzo_warning);
    if(destination.project==='zakupki')return saved;
  }
  return call('project_link',{...key,project:destination.project});
}

// Keep the original Kanzo objects (including order, comments and priorities).
// A shared task can have several supplier journals. Prefer its original
// journal when a board has no supplier filter.
function researchIndex(records){
  const byTask=new Map(), primary=new Map(), variants=new Map();
  for(const record of records){
    for(const link of record.links){
      if(!variants.has(link.task))variants.set(link.task,[]);
      const choices=variants.get(link.task);
      if(!choices.includes(record))choices.push(record);
      const owner=!byTask.has(link.task)||link.profile===record.profile&&link.id===record.id;
      if(owner)byTask.set(link.task,record);
      if(link.project==='zakupki'&&(owner||!primary.has(link.task)))primary.set(link.task,record);
    }
  }
  return {byTask,primary,variants};
}

function researchVariant(index,task,profile,phase){
  if(!profile&&!phase)return index.byTask.get(task);
  return index.variants.get(task)?.find(r=>(!profile||r.profile===profile)&&(!phase||r.phase===phase));
}

function researchTasks(tasks,index,profile,phase){
  const seen=new Set();
  return tasks.filter(t=>{
    if(!index.primary.has(t.id))return false;
    const r=researchVariant(index,t.id,profile,phase);
    if(!r)return false;
    const key=r.source_key??JSON.stringify([r.profile,r.id]);
    if(seen.has(key))return false;
    seen.add(key);
    return true;
  });
}
