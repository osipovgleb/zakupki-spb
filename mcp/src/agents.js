function installAgents({call,dialog,body,open,msg}){
  const native=globalThis.__TAURI__?.core?.invoke;
  const invoke=(op,data={})=>native('agent_bridge',{op,data});
  const button=(label,onclick,cls='btn')=>el('button',{type:'button',class:cls,onclick},label);
  const field=(label,control)=>el('label',{},label,control);
  const actions=(...children)=>el('div',{class:'entity-actions'},...children);
  const text=(value,rows,placeholder='')=>el('textarea',{class:'field',rows,placeholder,maxlength:8000},value);
  const current=pane=>dialog.open&&pane.isConnected;
  const error=e=>e.message||String(e);
  const report=(pane,e)=>{if(current(pane))msg(error(e));};
  const key=agent=>({name:agent.name,revision:agent.revision});
  const read=agent=>agent.revision?call('agent_get',key(agent)):Promise.resolve(agent);
  function page(title){
    open(title);
    const pane=el('section',{class:'agent-pane'});
    body.append(pane);
    return pane;
  }
  async function available(){
    const {items}=await call('agents');
    return items;
  }
  const {describe,modelPicker}=agentModels({invoke:native?invoke:null,button,field,current,error});
  function newAgent(){
    return {name:'',prompt:'',revision:0};
  }
  function directory(){brief.showTeam();}
  async function edit(ref,after){
    const pane=page(ref.name?'Настроить агента':'Новый агент');
    try{
      const agent=await read(ref);
      if(!current(pane))return;
      const name=el('input',{class:'field',required:true,maxlength:80,value:agent.name,readonly:!!agent.revision,placeholder:'Например, Снабженец'});
      const prompt=text(agent.prompt,4,'Например, сверь требования ТЗ с предложением поставщика и запиши расхождения в журнал.');
      prompt.required=true;
      const picker=modelPicker(pane);
      picker.set(agent);
      const submit=el('button',{type:'submit',class:'btn primary'},'Сохранить агента');
      const form=el('form',{class:'agent-editor'},field('Имя агента',name),field('Инструкции агента',prompt),
        picker.node,actions(submit));
      prompt.oninput=()=>fit(prompt);
      form.onsubmit=async e=>{
        e.preventDefault();
        if(submit.disabled)return;
        submit.disabled=true;
        try {
          const choice=picker.values();
          const data={...agent,...choice,name:name.value.trim(),prompt:prompt.value.trim()};
          const saved=await call('agent_save',data);
          if(current(pane)){toast('Агент сохранён');after(saved);}
        }catch(e){report(pane,e);}
        finally{submit.disabled=false;}
      };
      pane.append(form);fit(prompt);picker.load();
    }catch(e){report(pane,e);}
  }
  function switches(){
    const mode=el('select',{class:'field','aria-label':'Субагенты'},new Option('Решает агент','auto'),new Option('Указать число','count'),new Option('Без субагентов','off'));
    const count=el('input',{class:'field',type:'number',min:1,step:1,required:true,placeholder:'Сколько?','aria-label':'Число субагентов'});
    const full=el('input',{type:'checkbox'});
    const fullLabel=settingToggle('Полный доступ к Mac на этот запрос',full);
    const panel=el('div',{class:'agent-options'},el('div',{class:'delegation'},field('Субагенты',mode),count),fullLabel);
    mode.onchange=()=>count.hidden=mode.value!=='count';
    function apply(model){
      const enabled=model?.subagents!==false;
      if(!enabled||mode.disabled)mode.value=enabled?'auto':'off';
      mode.disabled=!enabled;mode.onchange();
    }
    function values(){
      const n=count.valueAsNumber;
      if(mode.value==='count'&&(!Number.isSafeInteger(n)||n<1))throw new Error('Укажите целое число субагентов больше нуля.');
      return {solo:mode.value==='off',count:mode.value==='count'?n:null,full:full.checked};
    }
    apply();
    return {panel,apply,full,values,mode};
  }
  function planFields(schedule){
    const name=el('input',{class:'field',maxlength:80,placeholder:'Например, Утренний подбор',readonly:!!schedule.name,value:schedule.name||''});
    const when=el('select',{class:'field'},new Option('По будням','1-5'),new Option('Ежедневно','*'),new Option('По понедельникам','1'),new Option('Свой cron','custom'));
    const at=el('input',{class:'field',type:'time',value:'09:00'});
    const cron=el('input',{class:'field',maxlength:160,value:schedule.cron||'0 9 * * 1-5'});
    const custom=el('div',{},field('Выражение cron · МСК',cron),el('p',{},'Минута, час, день месяца, месяц, день недели. Например, */30 9-18 * * 1-5 — каждые полчаса с 9:00 до 18:30 по будням.'));
    const time=field('Время · МСК',at);
    const node=el('section',{class:'plan-fields'},field('Название расписания',name),el('div',{class:'agent-pair'},field('Повторять',when),time),custom,
      el('p',{},'Расписание использует сохранённую копию настроек агента. Каждый запуск создаёт новый чат и расходует лимит Codex.'));
    if(schedule.cron)when.value='custom';
    when.onchange=()=>{custom.hidden=when.value!=='custom';time.hidden=!custom.hidden;};
    when.onchange();
    function values(){
      if(!name.value.trim()||(custom.hidden&&!at.value))throw new Error('Заполните название и время запуска.');
      const [hour,minute]=at.value.split(':').map(Number);
      return {name:name.value.trim(),version:schedule.version||0,cron:custom.hidden?[minute,hour,'*','*',when.value].join(' '):cron.value.trim()};
    }
    return {node,values};
  }
  async function schedules(){
    const pane=page('Расписания');
    pane.append(actions(button('＋ Создать расписание',()=>brief({schedule:{},draft:''}),'btn primary'),button('Обновить',schedules)),
      el('p',{},'Например, по будням к началу дня поручите агенту искать подходящие закупки. Время московское. Оставьте приложение запущенным, окно можно закрыть. Пропущенные запуски не повторяются.'));
    try{
      const {items}=await invoke('schedules');
      if(!current(pane))return;
      if(!items.length)pane.append(el('p',{},'Запланированных поручений пока нет.'));
      for(const job of items){
        const change=async(op,extra={})=>{
          try{
            await invoke(op,{name:job.name,version:job.version,...extra});
            if(current(pane))schedules();
          }catch(e){report(pane,e);}
        };
        const chat=async()=>{
          try{
            const result=await invoke('show',{thread:job.thread});
            if(current(pane))openConversation(result);
          }catch(e){report(pane,e);}
        };
        pane.append(el('article',{class:'plan-row'},el('strong',{},job.name),
          el('small',{},(job.enabled?'Включено':'На паузе')+' · '+job.cron+' МСК · '+job.agent),
          el('p',{},job.request),job.last_run?el('p',{},'Последняя попытка · '+ZakazLocale.fullTime(job.last_run)):null,
          job.error?el('div',{class:'chat-line error'},job.error):null,
          actions(job.thread?button('Открыть чат',chat,'btn primary'):null,
            button('Изменить',()=>brief({agent:{name:job.agent},schedule:job,draft:job.request})),
            button(job.enabled?'Пауза':'Возобновить',()=>change('schedule_toggle',{enabled:!job.enabled})),
            button('Удалить',()=>change('schedule_delete')))));
      }
    }catch(e){report(pane,e);}
  }
  async function chats(task=null,archived=false){
    const pane=page((archived?'Архив чатов':'Чаты')+(task?' по задаче №'+task:''));
    const more=button('Показать ещё',()=>load(more.offset));
    const list=el('div',{class:'chat-list'});
    pane.append(actions(button('Новый чат',()=>brief({task}),'btn primary'),
      button(archived?'Активные чаты':'Архив чатов',()=>chats(task,!archived)),button('Агенты',directory)),list,more);
    async function load(offset=0){
      more.hidden=true;
      try{
        const result=await invoke('list',{task,offset,archived});
        if(!current(pane))return;
        if(!result.items.length&&!offset)list.append(el('p',{},archived?'Архив чатов пуст.':'Чатов пока нет. Начните с вопроса об условиях закупки или проверке договора.'));
        for(const row of result.items){
          const line=button('',()=>openConversation(row),'ghost session-link');
          line.append(el('strong',{},row.subject),el('small',{},[row.agent,row.task?'Задача №'+row.task:'',ZakazLocale.fullTime(row.archived_at||row.updated_at)].filter(Boolean).join(' · ')));
          list.append(line);
        }
        more.hidden=result.next_offset==null;more.offset=result.next_offset;
      }catch(e){report(pane,e);}
    }
    await load();
  }
  const chatDrafts=new Map();
  function openConversation(session,back){
    if(session.task>0&&brief.openTaskChat){
      if(dialog.open)dialog.close();
      return brief.openTaskChat(session.task,session);
    }
    return conversation(session,back);
  }
  function conversation(session,back,inline=null) {
    const thread=session.thread;
    const pane=inline||page(session.agent+' · чат');
    const active=()=>inline?pane.isConnected:current(pane);
    const output=el('div',{class:'agent-reply','aria-label':'История переписки'});
    const progress=el('p',{role:'status'},'Загружаем историю…');
    const failure=el('p',{role:'status',class:'chat-error'});
    const showError=e=>{if(active())failure.textContent=e?error(e):'';};
    const input=text(inline?chatDrafts.get(thread)||'':'',2,'Задать следующий вопрос');
    input.setAttribute('aria-label','Сообщение агенту');
    if(inline)input.oninput=()=>{
      if(input.value)chatDrafts.set(thread,input.value);
      else chatDrafts.delete(thread);
    };
    const access=inline||session.task?null:switches();
    async function navigate(op,params){
      showError('');
      try{await invoke(op,params);}catch(e){showError(e);}
    }
    const reveal=url=>navigate('reveal_file',{url});
    const compact=button('Сжать контекст',()=>submit('compact'));
    compact.title='Команда /compact. История в приложении останется полной.';
    const older=button('Ранее',()=>update(true));
    const login=button('Войти по коду',async()=>{
      login.disabled=true;
      try{login.hidden=(await invoke('login')).signedIn;if(login.hidden)msg('Вход выполнен. Можно продолжать чат.');}
      catch(e){report(pane,e);}finally{login.disabled=false;}
    });
    login.hidden=older.hidden=true;
    let timer,busy=false,running=false,serial=0,oldest,partial,activeTurn,recipient=session.agent;
    const visible=()=>active()&&(!inline||!pane.parentElement.hidden&&!!pane.closest('#panel.shown'));
    const composer=chatComposer({input,invoke,openCodex:()=>navigate('open_codex',{thread}),submit,showError,visible,onChange:controls});
    const stage=el('div',{class:'chat-stage'},output,el('div',{class:'chat-dock'},progress,failure,composer.node));
    if(!inline)pane.append(el('p',{},[describe(session),session.task?'Задача №'+session.task:''].filter(Boolean).join(' · ')));
    const notice=el('span',{role:'status'});
    const earlier=button('Предыдущий чат',()=>follow(session.previous),'ghost');
    const next=button('Открыть продолжение',()=>follow(session.successor),'btn');
    const archive=button('',archiveChat,'ghost chat-archive');
    composerIcon(archive,'archive','Архивировать чат');
    archive.append('Архивировать чат');
    const historyTools=el('div',{class:'chat-history-tools'},older,earlier,notice,next,archive);
    pane.append(historyTools,stage);
    if(!inline){
      if(access)pane.append(access.panel);
      pane.append(actions(compact,login,back?button('К исследованию',back):null,button('Все чаты',()=>chats())));
    }
    const seen=new Set();
    let animated,loaded=false;
    async function follow(id){
      if(!id||busy||composer.locked())return;
      try{
        const chat=await invoke('show',{thread:id,before:1});
        if(visible())await openConversation({...chat,researchId:session.researchId},back);
      }catch(e){showError(e);}
    }
    async function archiveChat(){
      if(archive.disabled||archive.hidden||!visible())return;
      busy=true;clearTimeout(timer);serial++;
      controls();showError('');
      try{
        await invoke('archive_chat',{thread});
        session.archived_at=true;
      }catch(e){showError(e);}
      finally{busy=false;controls();update();}
    }
    function controls(){
      const archived=!!session.archived_at,continued=!!session.successor;
      composer.node.hidden=continued;
      if(access)access.panel.hidden=continued;
      composer.sync(running,busy||!loaded||continued,recipient,activeTurn);
      earlier.hidden=!session.previous;
      next.hidden=!continued;
      earlier.disabled=next.disabled=busy||composer.locked();
      compact.disabled=archive.disabled=!loaded||busy||running||composer.locked();
      archive.hidden=archived;
      archive.title=running?'Дождитесь ответа или остановите агента':'Архивировать чат в Kanzo и Codex';
      compact.hidden=running||archived;
      notice.textContent=continued?'Чат в архиве':archived?'Чат в архиве. Следующее сообщение откроет новый чат с историей.':
        session.partialHistory?'Агент получил часть переписки. Вся история доступна здесь.':'';
    }
    function author(name,working=false){
      return el('strong',{class:'chat-author'},brief.portrait(name,working?'working':'still'),name);
    }
    function activity(result){
      const name=result.delegate||session.agent;
      if(result.running){
        if(!running||name!==recipient)progress.replaceChildren(author(name,true),el('span',{}));
        progress.lastElementChild.textContent=result.progress||'Агент работает…';
      }else progress.replaceChildren();
      running=!!result.running;
      recipient=name;
      activeTurn=result.activeTurn;
    }
    function animateLatest(){
      const last=output.lastElementChild;
      const next=running&&last?.classList.contains('assistant')?last.querySelector('.chat-author'):null;
      const current=next?.firstElementChild.dataset.mascot===recipient?next:null;
      if(animated===current)return;
      if(animated?.isConnected){
        const name=animated.firstElementChild.dataset.mascot;
        animated.firstElementChild.replaceWith(brief.portrait(name));
      }
      if(current)current.firstElementChild.replaceWith(brief.portrait(recipient,'working'));
      animated=current;
    }
    async function submit(op){
      if(!loaded||busy||session.successor||composer.locked()||!visible())return;
      if((op==='send'||op==='steer')&&!input.value.trim())return input.focus();
      busy=true;controls();
      showError('');
      clearTimeout(timer);serial++;
      try{
        const record=brief.tenderFor?.(session.task);
        const researchId=session.researchId||record?.id;
        if(op==='steer'&&researchId&&decisionCommand(input.value)){
          throw new Error('Для решения об участии дождитесь окончания проверки или откройте карточку тендера.');
        }
        const decision=op==='send'&&researchId&&decisionCommand(input.value);
        if(decision){
          const r=await call('research_get',{id:researchId});
          if(record&&record.revision!==r.revision)throw new Error('Расчёт обновился. Сначала проверьте карточку тендера.');
          if(!r.links.some(link=>link.task===session.task))throw new Error('Откройте чат нужного тендера');
          await brief.decide(r,decision,input.value.trim());
          input.value='';chatDrafts.delete(thread);
          return;
        }
        const result=await invoke(op,{thread,prompt:input.value.trim(),...(op==='steer'?{activeTurn}:{}),...(op==='send'?{...access?.values(),researchId}:{})});
        if(!result.cancelled){
          if(result.saved===false)showError('Агент получил уточнение, но сохранить его в истории не удалось.');
          if(op==='send'||op==='steer'||op==='compact'&&input.value.trim()==='/compact'){input.value='';if(inline)chatDrafts.delete(thread);}
          if(access&&op==='send')access.full.checked=false;
          if(op==='send'&&result.thread&&result.thread!==thread&&visible()){
            await openConversation({...session,thread:result.thread,previous:thread,archived_at:null,
              successor:null,partialHistory:result.partialHistory},back);
          }
        }
      }catch(e){showError(e);}
      finally{busy=false;controls();update();}
    }
    async function update(previous=false){
      if(!visible()||busy)return;
      const seq=++serial;
      clearTimeout(timer);
      try{
        const result=await invoke('show',{thread,before:previous?oldest:null});
        if(!visible()||seq!==serial)return;
        loaded=true;
        session={...session,archived_at:result.archived_at,previous:result.previous,
          successor:result.successor,partialHistory:result.partialHistory??session.partialHistory};
        const height=output.scrollHeight;
        const atEnd=height-output.scrollTop-output.clientHeight<48;
        const initial=oldest==null;
        const entries=result.messages.filter(m=>!seen.has(m.seq));
        const elements=entries.map(m=>{
          seen.add(m.seq);
          const label=m.role==='assistant'?author(m.speaker||session.agent):
            m.role==='error'?el('strong',{},'Не удалось завершить запрос'):
            m.speaker?el('strong',{},m.role==='user'?'Для агента «'+m.speaker+'»':m.speaker):null;
          const line=el('div',{class:'chat-line '+m.role},label,chatMessageBody(m,reveal));
          if(m.role==='user')line.setAttribute('aria-label','Вы');
          return line;
        });
        if(previous||oldest==null){
          oldest=result.messages[0]?.seq??oldest;
          older.hidden=!result.more;
        }
        if(previous){
          output.prepend(...elements);output.scrollTop+=output.scrollHeight-height;
        }else{
          partial?.remove();
          for(const element of elements){
            const last=output.lastElementChild;
            if(element.classList.contains('event')&&element.textContent.startsWith('Запущено субагентов')&&last?.classList.contains('event')&&last.textContent.startsWith('Запущено субагентов'))last.remove();
            output.append(element);
          }
          activity(result);
          if(result.partial){
            partial=el('div',{class:'chat-line assistant'},author(recipient),chatMessageBody({role:'assistant',text:result.partial},reveal));
            output.append(partial);
          }
          // When revisiting a long report, start at its recommendation.
          const last=output.lastElementChild;
          if(initial&&!result.running&&last?.classList.contains('assistant')&&last.offsetHeight>output.clientHeight){
            output.scrollTop+=last.getBoundingClientRect().top-output.getBoundingClientRect().top;
          }else if(atEnd&&(initial||entries.length||result.partial))output.scrollTop=output.scrollHeight;
        }
        if(previous)activity(result);
        animateLatest();
        controls();
        if(running||inline)timer=setTimeout(update,running?1100:4000);
      }catch(e){
        if(!active()||seq!==serial)return;
        if(!inline)showError(e);
        running=false;
        progress.textContent='Не удалось прочитать чат.';
        if(inline)timer=setTimeout(update,4000);
      }
    }
    if(!inline)invoke('status').then(state=>{
      login.hidden=state.signedIn;
      access?.apply(state.models?.find(model=>model.id===session.model));
    }).catch(e=>report(pane,e));
    controls();update();
    return update;
  }
  function installTaskChat(panel,recordFor) {
    const host=el('section',{class:'task-agent-chat',hidden:true});
    const tabs=taskTabs(panel,host);
    if(!brief.chats)return tabs;
    let task=null,thread=null,poll;
    let selection=0,requested=null;
    function sync() {
      const next=panel.classList.contains('shown')&&state.on==='local'&&state.task>0?state.task:null;
      if(next!==task){
        requested=null;
        task=next;thread=null;selection++;
        clearTimeout(poll);tabs.reset();
        if(task)load(task,selection);
      }
    }
    function mount(chat,record){
      if(thread===chat.thread)return;
      thread=chat.thread;
      const pane=el('div',{});
      host.replaceChildren(pane);
      let refresh;
      tabs.connect(()=>{
        if(refresh)refresh();
        else refresh=conversation({...chat,researchId:record?.id},null,pane);
      });
    }
    async function load(id,version) {
      try{
        const chats=await brief.overview();
        if(version!==selection||state.task!==id)return;
        const record=recordFor(id);
        const matches=chats.filter(c=>c.task===id||record?.links?.some(link=>link.task===c.task)||
          record&&c.research?.id===record.id);
        const active=matches.filter(c=>!c.archived_at);
        const chat=requested||active.find(c=>c.phase==='working')||
          active.find(c=>c.thread===thread)||active[0]||matches.find(c=>!c.successor)||matches[0];
        if(chat)mount(chat,record);
      }catch{}
      finally{if(version===selection)poll=setTimeout(()=>load(id,version),4000);}
    }
    const observer=new MutationObserver(sync);
    observer.observe(panel,{attributes:true,attributeFilter:['aria-hidden']});
    observer.observe($('#p-key'),{childList:true});
    brief.openTaskChat=async(id,chat)=>{
      if(task!==id)await openTask(id);
      sync();
      if(task!==id)return;
      requested={...chat,task:id};
      mount(requested,recordFor(id));
      tabs.open();
    };
    sync();
    return tabs;
  }
  async function started(record,thread){
    try{
      const saved=await call('research_started',{id:record.id,thread});
      return {record:saved,warning:saved.kanzo_warning};
    }catch(e){
      return {warning:'Чат создан. Не удалось обновить этап на доске. '+error(e)};
    }
  }
  async function brief(options={}){
    const {task,item,back,schedule}=options;
    const pane=page(schedule?'Запуск по расписанию':task?'Поручение по задаче №'+task:'Поручить агенту');
    pane.append(el('p',{},'Загружаем агентов…'));
    try {
      const requested=options.agent?.name;
      const agents=await available();
      if(!current(pane))return;
      if(!agents.length){
        const create=()=>edit(newAgent(),saved=>saved?brief({...options,agent:saved}):brief(options));
        pane.replaceChildren(el('p',{},'Чтобы поручить задачу, создайте агента.'),
          actions(button('Создать агента',create,'btn primary'),back?button('К результатам',back):null));
        return;
      }
      const chosen=el('select',{class:'field','aria-label':'Агент'});
      agents.forEach((a,i)=>chosen.add(new Option(a.name,String(i))));
      const selected=agents.findIndex(a=>requested?a.name===requested:a.main);
      if(selected<0&&(agents.length>1||requested)){
        chosen.add(new Option('Выберите агента',''),0);
        chosen.options[0].disabled=true;
        chosen.selectedIndex=0;
      }else chosen.selectedIndex=Math.max(0,selected);
      const input=text(options.draft??(task||item?'Стоит ли участвовать? Дай рекомендацию с обоснованием по срокам, расходам и рискам. Карточку пока не меняй.':''),4,'Опишите задачу и укажите, какие данные проверить.');
      input.classList.add('brief-task');
      const plan=schedule?planFields(schedule):null;
      const run=button(schedule?'Сохранить расписание':'Запустить агента',async()=>{
        if(run.disabled)return;
        const snapshot=agent;
        const request=input.value.trim();
        busy=true;sync();msg('');
        try{
          const launch=schedule?plan.values():{full:false,researchId:options.record?.id,finishResearch:!!options.research,finishPackage:options.record?.workflow==='approved'};
          const data=await configuredRequest(await read(snapshot),{task,item,request,plan:options.plan},invoke);
          if(!current(pane))return;
          const reply=await invoke(schedule?'schedule_save':'start',{...data,...launch});
          if(reply.cancelled)return;
          if(schedule){if(current(pane))schedules();return;}
          if(options.record?.phase==='queued'){
            const {warning}=await started(options.record,reply.thread);
            if(warning)toast(warning);
          }
          if(current(pane))await openConversation({thread:reply.thread,agent:snapshot.name,model:data.model,task,options:reply.options},options.research?back:null);
          else toast('Агент запущен. Ход работы виден в «Агентах».');
        }catch(e){report(pane,e);}
        finally{busy=false;if(current(pane))sync();}
      },'btn primary');
      let agent=null,busy=false;
      const sync=()=>{
        run.disabled=!native||busy||!agent||!input.value.trim();
        chosen.disabled=input.disabled=busy;
      };
      chosen.onchange=()=>{
        agent=chosen.value?agents[Number(chosen.value)]:null;
        sync();msg('');
      };
      input.oninput=()=>{fit(input);sync();};
      const title=item?.title||options.title;
      pane.replaceChildren(...[
        title&&el('strong',{class:'brief-title'},title),
        field('Агент',chosen),field('Что сделать',input),plan?.node,
        el('div',{class:'row brief-actions'},back?button('К результатам',back):null,native&&task?button('Чаты задачи',()=>chats(task)):null,
          schedule?button('К расписаниям',schedules):null,run)
      ].filter(Boolean));
      fit(input);
      chosen.focus({preventScroll:true});
      chosen.onchange();
    }catch(e){report(pane,e);}
  }
  if(native)installDataSettings({invoke,button,error});
  brief.chats=native?chats:null;
  brief.overview=async()=>native?(await invoke('overview')).items:[];
  brief.conversation=openConversation;
  brief.installTaskChat=installTaskChat;
  brief.available=available;
  brief.startResearch=async record=>{
    try{
      return await startTenderResearch(record,{available,read,invoke:native?invoke:null,started});
    }catch(e){
      if(native&&record.created&&record.phase==='queued'){
        await invoke('tender_start_error',{id:record.id,revision:record.revision,error:error(e).slice(0,1000)}).catch(()=>{});
      }
      throw e;
    }
  };
  brief.describe=describe;
  brief.edit=agent=>edit(agent||newAgent(),directory);
  brief.schedules=native?schedules:null;
  brief.personal=native?invoke:call;
  brief.reply=native?(chat,request,researchId)=>invoke('send',{thread:chat.thread,prompt:request,researchId}):null;
  brief.teamButton=button('Агенты',directory,'ghost');
  brief.teamButton.prepend(icon('human'));
  brief.teamButton.title='Агенты';
  return brief;
}
