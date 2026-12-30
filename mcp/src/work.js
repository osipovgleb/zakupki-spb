// Only accept drags originating from a purchase in this window. No purchase
// data is written to the system drag pasteboard.
const purchaseSources=new WeakMap();
function draggablePurchase(node,source){
  node.draggable=true;
  purchaseSources.set(node,source);
  return node;
}

function installPurchaseDrop(nav,labButton,state,drop,{orders,notes}={}){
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
    const source=purchaseSources.get(event.target)||purchaseSources.get(event.target.closest?.('.card,.feed-row,.local-result'));
    if(!source||event.defaultPrevented||state.group||state.on!=='local')return;
    dragSource=source;
    nav.classList.add('accepts-purchase');
    event.dataTransfer.effectAllowed=state.dragging?'move':'copyMove';
    if(!event.dataTransfer.types.includes('text/plain'))event.dataTransfer.setData('text/plain','Закупка');
  });
  nav.ownerDocument.addEventListener('dragend',finishDrag,true);
  function dropBoard(event){
    if(!dragSource||state.on!=='local')return null;
    // Keep one drop surface while crossing the nested labels, icons and counters.
    let hit=event.target;
    if(hit===nav){
      hit=Array.from(nav.children).find(item=>{
        const rect=item.getBoundingClientRect();
        return event.clientY>=rect.top&&event.clientY<rect.bottom&&event.clientX>=rect.left&&event.clientX<rect.right;
      });
      if(!hit)return null;
    }
    if(labButton.contains(hit))return labButton;
    if(orders?.contains(hit))return orders;
    if(notes?.contains(hit))return notes;
    const node=hit.closest('.item[data-slug]');
    return node&&state.board?.projects.some(p=>p.slug===node.dataset.slug)?node:null;
  }
  function accept(event){
    const target=dropBoard(event);
    highlight(target);
    if(!target)return;
    event.preventDefault();
    event.dataTransfer.dropEffect=state.dragging?'move':'copy';
  }
  nav.addEventListener('dragenter',accept);
  nav.addEventListener('dragover',accept);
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
      target===orders?{orders:true,name:'Закупки'}:target===notes?{notes:true,name:'Мои задачи'}:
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
  const key={id:source.id};
  if(destination.research)return call('research_enqueue',source.from_feed?{...key,from_feed:true}:key);
  if(!destination.project)throw new Error('Выберите доску');
  if(source.from_feed){
    const saved=await call('feed_save',key);
    if(saved.kanzo_warning)throw new Error(saved.kanzo_warning);
    if(destination.project==='zakupki')return saved;
    key.id=saved.id||source.id;
  }
  return call('project_link',{...key,project:destination.project,...(source.moveFromResearch?{move_from_research:true}:{})});
}

// Key the feed by public procedure so external purchases cannot match its rows.
function feedCardIndex(placements,records){
  const index=new Map(placements.map(p=>[p.source_key,{task:p.task,projects:p.projects}]));
  for(const record of records){
    if(!record.source_key?.startsWith('estore:'))continue;
    const entry=index.get(record.source_key)||{};
    entry.record??=record;
    index.set(record.source_key,entry);
  }
  return index;
}

// Reuse Kanzo's tasks so cards retain their order, comments and priorities.
function researchIndex(records){
  const byTask=new Map(),primary=new Map();
  for(const record of records){
    for(const link of record.links){
      byTask.set(link.task,record);
      if(link.project==='zakupki'&&record.in_research)primary.set(link.task,record);
    }
  }
  return {byTask,primary};
}
function researchTasks(tasks,index){
  return tasks.filter(task=>index.primary.has(task.id));
}
