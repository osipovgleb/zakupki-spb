// UI glue for the Kanzo 0.4.3 browser client. Settings and execution live in Rust.
(() => {
  "use strict";
  // Network notifications are unavailable on this internal board.
  offered = true;
  const byId = id => document.getElementById(id);
  const node = (tag, text) => {
    const el = document.createElement(tag);
    el.textContent = text;
    return el;
  };
  let prefs = {roles: [], views: [], configured: false};
  const call = async (op, data={}) => {
    const r = await fetch('/workspace/' + op, {method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)});
    const v = await r.json();
    if (!r.ok) throw new Error(v.error || 'Запрос не выполнен');
    return v;
  };
  const bar = node('section','');
  bar.id = 'purchase-bar';
  bar.innerHTML = '<a href="/purchases">Закупки и договоры ↗</a><button id="agent-pref">Агенты</button><span></span><button id="all-purchases">Все</button><div id="purchase-views"></div><button id="add-view">+ Вид</button>';
  document.querySelector('main header').after(bar);
  function welcome() {
    const empty = byId('columns').querySelector(':scope > .empty');
    if (!empty || !state.board || state.board.projects.length) return;
    const start = node('a','Добавить закупку');
    start.href = '/purchases';
    start.className = 'btn primary';
    const logo = node('img','');
    logo.src = '/logo.png';
    logo.alt = '';
    logo.width = 48;
    empty.replaceChildren(logo, node('h1','Закупки Петербурга'),
      node('p','Создайте профиль поставщика и добавьте закупку по ссылке. Её карточка появится здесь, и вы сможете поручить агенту проверить цены и условия.'), start);
  }
  new MutationObserver(welcome).observe(byId('columns'),{childList:true});
  welcome();
  const actions = node('div','');
  actions.id = 'task-tools';
  actions.innerHTML = '<button id="invoke-agent">Запустить агента</button><a id="edit-purchase" hidden>Решение и договор ↗</a>';
  byId('p-title').after(actions);
  const dialog = node('dialog','');
  dialog.id = 'purchase-dialog';
  dialog.innerHTML = '<div class="p-head"><strong></strong><button aria-label="Закрыть">×</button></div><div id="purchase-body"></div><div id="purchase-message" role="status"></div>';
  document.body.append(dialog);
  dialog.querySelector('button').onclick = () => dialog.close();
  dialog.addEventListener('keydown', e => e.stopPropagation());
  const body = byId('purchase-body');
  const msg = s => byId('purchase-message').textContent = s;
  function open(label) {
    dialog.querySelector('strong').textContent = label;
    body.replaceChildren(); msg('');
    if (!dialog.open) dialog.showModal();
  }
  const fail = e => msg(e.message);
  function apply(q) {
    byId('filter').value = '';
    paintQuery(byId('filter'));
    setFilters(q ? [q] : []);
    selected();
  }
  function selected() {
    const q = filterQuery();
    byId('all-purchases').classList.toggle('chosen', !q);
    for (const el of byId('purchase-views').children) el.classList.toggle('chosen', el.dataset.q === q);
  }
  new MutationObserver(selected).observe(byId('filters'),{childList:true});
  async function refresh() {
    prefs = await call('settings');
    byId('purchase-views').replaceChildren();
    for (const item of prefs.views) {
      const button = node('button', item.name);
      button.dataset.q = item.query; button.title = item.query;
      button.onclick = () => apply(item.query);
      byId('purchase-views').append(button);
    }
    selected();
  }
  byId('all-purchases').onclick = () => apply('');
  function configure(role) {
    open(role ? 'Роли агентов' : 'Сохранённые виды');
    const items = role ? prefs.roles : prefs.views;
    body.innerHTML = '<label>Выбрать<select id="pref-choose"></select></label><label>Название<input id="pref-name" maxlength="80"></label>' +
      (role ? '<label>Модель<input id="pref-model" placeholder="ID модели у вашего провайдера"></label><label>Базовый промпт<textarea id="pref-value" rows="6" placeholder="Сверь цены по всем позициям лота и посчитай затраты на доставку."></textarea></label><p>Все роли используют один набор инструментов MCP.</p>' :
      '<label>Фильтр Kanzo<input id="pref-value" placeholder="tag:выборгский tag:нет-цены"></label><p>Выборка обновляется по меткам задач. Например, tag:выборгский, tag:от-300000 или tag:нет-цены. Несколько условий через пробел действуют одновременно.</p>') +
      '<button class="do" id="pref-save">Сохранить</button>';
    const choose=byId('pref-choose');
    choose.add(new Option(role ? '＋ Создать роль' : '＋ Создать вид',''));
    for (const item of items) choose.add(new Option(item.name,item.name));
    const current = () => items.find(r => r.name === choose.value);
    choose.onchange = () => {
      const p=current();
      byId('pref-name').value=p?.name||'';
      byId('pref-name').readOnly=!!p;
      if (role) byId('pref-model').value=p?.model||'';
      byId('pref-value').value = role ? (p?.prompt||'') : (p?.query||filterQuery());
      msg('');
    };
    choose.onchange();
    byId('pref-save').onclick = async () => {
      const payload={name:byId('pref-name').value.trim(),revision:current()?.revision||0};
      const value=byId('pref-value').value.trim();
      if(role){payload.model=byId('pref-model').value.trim();payload.prompt=value;}
      else payload.query=value;
      try {
        await call(role?'role_save':'view_save', payload);
        await refresh();
        if(!role) apply(value);
        dialog.close(); toast('Сохранено');
      }catch(e){fail(e);}
    };
  }
  byId('agent-pref').onclick=()=>configure(true);
  byId('add-view').onclick=()=>configure(false);
  const link=byId('edit-purchase');
  const panel=byId('panel');
  async function updateLink(){
    const id=state.task;
    link.hidden=true;
    if(!id)return;
    const {card}=await call('task_context',{task:id});
    if(card && id===state.task){
      link.href='/edit?'+new URLSearchParams({profile:card.profile,id:card.id});
      link.hidden=false;
    }
  }
  new MutationObserver(()=>updateLink().catch(e=>toast(e.message))).observe(byId('p-key'),{childList:true,subtree:true});
  new MutationObserver(()=>updateLink().catch(e=>toast(e.message))).observe(panel,{attributes:true,attributeFilter:['aria-hidden']});
  const active=new Set();
  byId('invoke-agent').onclick=async () => {
    const task=state.task;
    open('Агент · задача №'+task);
    try {
      const [ctx]=await Promise.all([call('task_context',{task}),refresh()]);
      if(!dialog.open)return;
      body.innerHTML='<label>Роль<select id="run-role"></select></label><label>Поручение<textarea rows="4" id="run-instruction" placeholder="Что нужно сделать с этой закупкой?"></textarea></label><p id="provider-note"></p><button id="run-now" class="do">Запустить</button>';
      for (const r of prefs.roles) byId('run-role').add(new Option(r.name+' · '+r.model,r.name));
      const btn=byId('run-now');
      byId('provider-note').textContent=prefs.configured?'Текст задачи, комментарии, закупка и ответы MCP передаются выбранной модели. Ответ появится в обсуждении.':'Для запуска укажите MODEL_BASE_URL в .env и пересоздайте контейнер agents.';
      if(!prefs.roles.length){btn.textContent='Создать роль';btn.onclick=()=>configure(true);}
      else {
        btn.disabled=!prefs.configured||active.has(task);
        if(active.has(task))btn.textContent='Выполняется…';
        btn.onclick=async () => {
          const r=prefs.roles.find(p=>p.name===byId('run-role').value);
          const instruction=byId('run-instruction').value.trim();
          if(!instruction)return msg('Напишите поручение');
          active.add(task);btn.disabled=true;msg('Агент работает…');
          try{
            const result=await call('run',{task,role:r.name,revision:r.revision,instruction});
            if(btn.isConnected)msg(result.error||result.warning||result.output);
            if(state.task===task)await refreshTask();
            await loadBoard();
          }catch(e){if(btn.isConnected)fail(e);}
          finally{btn.disabled=false;active.delete(task);}
        };
      }
      for (const log of ctx.runs){
        const details=node('details','');
        details.append(node('summary',log.role+' · '+new Date(log.recorded_at).toLocaleString('ru-RU')));
        details.append(node('p',[log.instruction,log.error||log.output,(log.tools||[]).join(' → ')].join('\n')));
        body.append(details);
      }
    }catch(e){fail(e);}
  };
  refresh().catch(e=>toast(e.message));
  updateLink().catch(e=>toast(e.message));
})();
