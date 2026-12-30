// Search the public registry before a supplier profile or a Codex account exists.
function installDiscovery({call,dialog,body,open,catalog,brief,bar}){
  const button=(label,onclick,cls='')=>el('button',{type:'button',class:cls,onclick},label);
  let lastTerm='', lastMax='', results=null;
  const price = value => Number(value).toLocaleString('ru-RU',{maximumFractionDigits:2})+' ₽';
  function row(item) {
    const [date,time]=item.deadline.split('T');
    const link=el('a',{href:item.detail_url,target:'_blank',rel:'noopener noreferrer'},item.title);
    const deadline=date.split('-').reverse().join('.')+' в '+time+' МСК';
    return el('article',{class:'lot'},
      el('div',{class:'lot-top'},link,el('strong',{},price(item.max_sum))),
      el('p',{},item.customer),
      el('div',{class:'lot-details'},'До '+deadline,' · Предложений '+(item.offer_count??'—')),
      el('div',{class:'entity-actions'},
        button('Проверить с агентом',()=>brief({item,back:()=>search()}),'do'),
        button('На доску',()=>catalog.edit(null,'',item))));
  }
  function search(term) {
    open('Найти закупки');
    const q=el('input',{value:term??lastTerm,required:true,maxlength:120,placeholder:'Например, картридж'});
    const max=el('input',{value:lastMax,inputmode:'decimal',placeholder:'Без лимита'});
    const run=el('button',{type:'submit',class:'do'},'Найти');
    const list=el('div',{'aria-live':'polite'});
    const form=el('form',{class:'lot-form'},el('label',{},'Товар или услуга',q),el('label',{},'Цена до, ₽',max),run);
    body.append(el('section',{class:'discovery'},form,el('p',{},'В открытый реестр Петербурга уйдут название и лимит цены. Укажите только общедоступные сведения.'),list));
    function show(data) {
      const count='Показано '+data.shown+' из '+data.matched+' подходящих · просмотрено '+data.unique_seen;
      list.replaceChildren(el('p',{},count+(data.all_pages_read?'':' · проверена часть страниц')+
        (data.history_warning?' · история не сохранена':'')));
      if(data.rows.length)list.append(...data.rows.map(row));
      else list.append(el('strong',{},'Открытых закупок не нашли'),el('p',{},'Попробуйте более общее название или увеличьте лимит цены.'));
    }
    form.onsubmit=async e=>{
      e.preventDefault();
      if(run.disabled)return;
      const word=q.value.trim(),limit=max.value.replace(/\s/g,'').replace(',','.');
      if(!word){q.focus();return;}
      if(limit&&!/^\d{1,15}(\.\d{1,2})?$/.test(limit)){
        list.textContent='Введите сумму в рублях, например 150000.';max.focus();return;
      }
      run.disabled=q.disabled=max.disabled=true;
      list.textContent='Ищем в названиях закупок и составе лотов…';
      lastTerm=word;lastMax=max.value;results=null;
      try {
        const data=await call('pick',{terms:[word],filters:limit?{max:limit}:{},pages:3,top:10});
        if(!list.isConnected)return;
        results=data;show(data);
      } catch(error){
        list.replaceChildren(el('strong',{},'Не удалось получить данные реестра'),el('p',{},error.message+' Попробуйте ещё раз.'));
      } finally {run.disabled=q.disabled=max.disabled=false;}
    };
    if(term)form.requestSubmit();
    else if(results)show(results);
    else q.focus();
  }
  const nav=button('Найти закупки',()=>search(),'ghost');
  nav.prepend(icon('search'));nav.title='Найти закупки в реестре';
  document.getElementById('entities').prepend(nav);
  function welcome() {
    const empty=document.querySelector('#columns > .empty');
    bar.hidden=!state.board?.projects.length;
    if(!empty||!state.board||state.board.projects.length||empty.querySelector('.first-search'))return;
    const query=el('input',{placeholder:'Например, бумага А4','aria-label':'Что вы поставляете?',maxlength:120,required:true});
    const form=el('form',{class:'first-search'},icon('search'),query,el('button',{type:'submit',class:'btn primary'},'Найти закупки'));
    form.onsubmit=e=>{e.preventDefault();if(query.value.trim())search(query.value.trim());};
    form.onkeydown=e=>e.stopPropagation();
    const examples=['Картриджи','Мебель','Уборка'].map(label=>button(label,()=>{query.value=label;query.focus();}));
    empty.classList.add('first-run');
    empty.replaceChildren(el('div',{class:'first-caption'},'Электронный магазин Санкт-Петербурга'),
      el('h1',{},'Что вы поставляете?'),
      el('p',{},'Найдите, кто закупает ваш товар, сколько готов заплатить и когда нужно подать предложение. Агент поможет проверить сроки, расходы и риски.'),
      form,el('div',{class:'first-examples'},...examples),
      el('div',{class:'first-other'},button('Добавить по ссылке',()=>catalog.edit()),button('Поручить агенту',()=>brief())));
  }
  new MutationObserver(welcome).observe(document.getElementById('columns'),{childList:true});
  welcome();
}
