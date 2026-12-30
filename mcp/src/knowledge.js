function showKnowledge({host,call,open,dialog,body,msg,field,button,createEntry,message,isCurrent}){
  function editKnowledge(item={revision:0,title:'',code:'',description:''},refresh){
    open(item.knowledge?'Редактировать знание':'Новое знание');
    const title=el('input',{class:'field',name:'title',value:item.title,maxlength:120,required:true});
    const code=el('input',{class:'field',name:'code',value:item.code,maxlength:80,spellcheck:false,autocapitalize:'none',
      placeholder:'Сгенерируется из русского названия'});
    const description=el('textarea',{class:'field',name:'description',rows:4,maxlength:8000,required:true},
      item.description);
    description.oninput=()=>fit(description);
    const save=el('button',{type:'submit',class:'btn primary'},'Сохранить');
    const form=el('form',{class:'knowledge-editor'},field('Русское название',title),field('Латинское название',code),
      field('Описание',description),el('div',{class:'entity-actions'},save));
    form.onsubmit=async e=>{
      e.preventDefault();
      if(save.disabled)return;
      save.disabled=true;
      try{
        await call('knowledge_save',{knowledge:item.knowledge,revision:item.revision,
          title:title.value,code:code.value,description:description.value});
        if(form.isConnected&&dialog.open)dialog.close();
        await refresh();
      }catch(e){
        if(form.isConnected&&dialog.open)msg(message(e));
      }finally{save.disabled=false;}
    };
    body.append(form);fit(description);title.focus();
  }

  const search=el('input',{type:'search',class:'workspace-filter',placeholder:'Поиск знаний',
    'aria-label':'Поиск знаний',maxlength:300,autocomplete:'off'});
  const add=createEntry('new-knowledge','Знания',()=>editKnowledge(undefined,refresh),
    {'aria-label':'Добавить знания'});
  const list=el('div',{class:'knowledge-list'});
  const status=el('p',{class:'team-sub knowledge-status',role:'status'});
  const more=button('Показать ещё',()=>load(offset));
  let offset,debounce,request=0;
  async function load(start=0){
    if(!isCurrent())return;
    const seq=++request;
    const current=()=>isCurrent()&&seq===request;
    const query=search.value.trim();
    more.hidden=true;
    status.textContent='Загрузка…';
    try{
      const data=await call('knowledge_get',{query,offset:start});
      if(!current())return;
      if(!start)list.replaceChildren();
      for(const item of data.items){
        list.append(catalogResult(icon('news'),item.title,item.description,
          el('code',{class:'mono',title:item.code},item.code),()=>editKnowledge(item,refresh)));
      }
      offset=data.next_offset;
      more.hidden=offset==null;
      status.textContent=list.childElementCount?'':query?'Ничего не найдено':'Знаний пока нет';
    }catch(e){
      if(current())status.replaceChildren(message(e),' ',button('Повторить',()=>load(start)));
    }
  }
  function refresh(){
    clearTimeout(debounce);
    return load();
  }
  search.oninput=()=>{
    request++;
    clearTimeout(debounce);
    more.hidden=true;
    list.replaceChildren();
    status.textContent='';
    debounce=setTimeout(load,180);
  };
  host.replaceChildren(el('header',{},
    el('div',{class:'info'},el('h1',{},'Знания')),search,add),
    el('div',{class:'results catalog-results knowledge-scroll'},list,status,more));
  return load();
}
