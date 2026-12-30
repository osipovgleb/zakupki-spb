// Keep the editor, conversation and linked records mounted while switching tabs.
function taskTabs(panel,chat){
  const card=panel.querySelector('.body:not(.note-drawer-body)');
  card.id='task-card';
  chat.id='task-chat';
  const notes=el('section',{id:'task-notes',class:'task-section radar-detail',hidden:true});
  const purchases=el('section',{id:'task-purchases',class:'task-section radar-detail',hidden:true});
  const files=el('section',{id:'task-files',class:'task-section',hidden:true});
  const properties=el('section',{id:'task-properties',class:'task-section',hidden:true});
  const bar=el('div',{class:'task-tabs',role:'tablist','aria-label':'Задача',hidden:true});
  const pages=[card,chat,notes,purchases,files,properties];
  const labels=['Карточка','Чат','Задачи','Закупки','Документы','Свойства'];
  const tabs=pages.map((page,i)=>el('button',{
    type:'button',class:'ghost',role:'tab',id:page.id+'-tab','aria-controls':page.id,
    'aria-label':labels[i],onclick:()=>select(i)
  },labels[i]));
  bar.append(...tabs);
  panel.querySelector('#p-key').after(bar);
  panel.append(chat,notes,purchases,files,properties);
  let active=0,onChat,onFiles,study=false;
  const offsets=new Map();
  const scrollBox=page=>page===chat?chat.querySelector('.agent-reply'):page;
  function paint(){
    bar.hidden=!onChat&&!study;
    pages.forEach((page,i)=>{
      const available=i===0||(page===chat?!!onChat:study);
      tabs[i].hidden=!available;
      page.hidden=i!==active;
      tabs[i].setAttribute('aria-selected',String(i===active));
      tabs[i].tabIndex=i===active?0:-1;
      if(!bar.hidden&&available){
        page.setAttribute('role','tabpanel');
        page.setAttribute('aria-labelledby',tabs[i].id);
      }else{
        page.removeAttribute('role');
        page.removeAttribute('aria-labelledby');
      }
    });
  }
  function select(index){
    if(index===active||tabs[index].hidden)return;
    const previous=pages[active],page=pages[index];
    offsets.set(previous,scrollBox(previous)?.scrollTop||0);
    active=index;
    paint();
    if(page===chat)onChat();
    if(page===files)onFiles?.();
    if(page===properties)fit($('#p-desc'));
    if(page===card){
      // Kanzo may have refitted the textareas while the card was hidden.
      for(const id of ['#p-title','#p-desc','#p-comment'])fit($(id));
    }
    const target=scrollBox(page);
    if(target)target.scrollTop=offsets.get(page)||0;
  }
  bar.onkeydown=event=>{
    const visible=tabs.filter(tab=>!tab.hidden);
    const i=visible.indexOf(event.target),n=visible.length;
    if(i===-1)return;
    const target={ArrowLeft:(i+n-1)%n,ArrowRight:(i+1)%n,Home:0,End:n-1}[event.key];
    if(!Number.isInteger(target))return;
    event.preventDefault();event.stopPropagation();
    select(tabs.indexOf(visible[target]));visible[target].focus();
  };
  paint();
  return {
    notes,purchases,files,properties,
    study(available,loadFiles){
      if(active>=2)select(0);
      study=available;
      panel.classList.toggle('has-study-tabs',study);
      for(const page of [files,properties]){
        offsets.delete(page);
        page.scrollTop=0;
      }
      for(const page of [notes,purchases]){
        page.replaceChildren();
        offsets.delete(page);
      }
      onFiles=study?loadFiles:null;
      paint();
    },
    connect(show){
      onChat=show;
      panel.classList.add('has-task-chat');
      paint();
      if(pages[active]===chat)show();
    },
    card:()=>select(0),
    showTasks:()=>select(2),
    countTasks(count){
      const text=labels[2]+(count?' · '+count:'');
      tabs[2].firstChild.textContent=text;
      tabs[2].setAttribute('aria-label',text);
    },
    showPurchases:()=>select(3),
    open:()=>select(1),
    reset(){
      select(0);
      offsets.clear();
      card.scrollTop=0;
      panel.classList.remove('has-task-chat');
      chat.replaceChildren();
      onChat=null;
      paint();
    }
  };
}
