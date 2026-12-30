// UI glue for the Kanzo 0.4.3 browser client.
(() => {
  "use strict";
  // Network notifications are unavailable on this internal board.
  offered = true;
  const initial=!location.hash&&!location.search;
  const byId = id => document.getElementById(id);
  const node = (tag, text) => {
    const el = document.createElement(tag);
    el.textContent = text;
    return el;
  };
  let prefs = {views: []};
  const call = async (op, data={}) => {
    let r;
    try { r = await fetch('/workspace/' + op, {method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)}); }
    catch { throw new Error('Не удалось связаться с сервером. Проверьте подключение и повторите попытку.'); }
    let v;
    try { v = await r.json(); }
    catch { throw new Error('Не удалось прочитать ответ сервера. Обновите страницу и повторите попытку.'); }
    if (!r.ok) throw new Error(globalThis.ZakazLocale?.error(v.error || '') || 'Запрос не выполнен');
    return v;
  };
  const bar = node('section','');
  bar.id = 'purchase-bar';
  bar.innerHTML = '<button id="all-purchases">Все</button><div id="purchase-views"></div><button id="add-view" title="Создать карточку фильтра">Карточка</button><button id="new-purchase">Закупка</button>';
  document.querySelector('main header').after(bar);
  for(const id of ['add-view','new-purchase'])byId(id).prepend(icon('plus'));
  const actions = node('div','');
  actions.id = 'task-tools';
  actions.innerHTML = '<button id="invoke-agent">Поручить агенту</button><button id="edit-purchase" hidden>Решение и результат</button>';
  byId('p-title').after(actions);
  const documents = node('section','');
  documents.id = 'task-documents'; documents.className = 'section';
  documents.innerHTML = '<h3>Договоры и документы <span id="task-documents-count"></span></h3><p id="task-documents-note"></p><ul id="task-documents-list" class="document-list"></ul><button class="btn" id="task-documents-all" hidden>Все документы</button><form id="task-document-upload" method="post" action="/contracts/upload" data-doc-upload hidden><label>Тип документа<select name="kind"></select></label><label>Файл<input type="file" name="file" required></label><p>До 20 МБ. Документ будет прикреплён к этой закупке.</p><button type="submit">Прикрепить документ</button><p data-upload-status role="status"></p></form>';
  byId('p-comments').closest('.section').before(documents);
  const documentForm = byId('task-document-upload');
  for (const [value,label] of Object.entries(globalThis.ZakazDocuments.kinds)) documentForm.elements.namedItem('kind').add(new Option(label,value));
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
    body.replaceChildren(); msg(''); dialog.scrollTop=0;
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
  byId('add-view').onclick=()=>{
    open('Карточки фильтров');
    const items=prefs.views;
    body.innerHTML='<label>Выбрать<select id="pref-choose"></select></label><label>Название<input id="pref-name" maxlength="80"></label>'+
      '<label>Фильтр Kanzo<input id="pref-value" placeholder="tag:выборгский tag:нет-цены"></label><p>Несколько условий через пробел действуют одновременно.</p>'+
      '<button class="do" id="pref-save">Сохранить</button>';
    const choose=byId('pref-choose');
    choose.add(new Option('＋ Создать карточку',''));
    for(const item of items)choose.add(new Option(item.name,item.name));
    const current=()=>items.find(v=>v.name===choose.value);
    choose.onchange=()=>{
      const p=current();
      byId('pref-name').value=p?.name||'';
      byId('pref-name').readOnly=!!p;
      byId('pref-value').value=p?.query||filterQuery();
      msg('');
    };
    choose.onchange();
    byId('pref-save').onclick=async()=>{
      const query=byId('pref-value').value.trim();
      try{
        await call('view_save',{name:byId('pref-name').value.trim(),revision:current()?.revision||0,query});
        await refresh();
        apply(query);
        dialog.close(); toast('Сохранено');
      }catch(e){fail(e);}
    };
  };
  const link=byId('edit-purchase');
  const panel=byId('panel');
  let documentRequest = 0;
  const catalog=installCatalog({call,dialog,body,open,msg,updateLink});
  byId('new-purchase').onclick=()=>catalog.edit();
  globalThis.ZakazDocuments.bind(documentForm, async () => {await updateLink();await catalog.list();});
  async function updateLink(){
    const request = ++documentRequest;
    const id=state.task;
    link.hidden=true;
    documentForm.hidden = true;
    byId('task-documents-all').hidden = true;
    byId('task-documents-count').textContent = '';
    byId('task-documents-list').replaceChildren();
    byId('task-documents-note').textContent = id ? 'Загружаем документы…' : '';
    if(!id)return;
    const context=await call('task_context',{task:id});
    if (id !== state.task || request !== documentRequest) return;
    const {card}=context;
    if(card){
      link.onclick=()=>catalog.edit({...card,task:id});
      link.hidden=false;
      const key = String(card.profile)+'/'+String(card.id);
      if (documentForm.dataset.card !== key) {
        documentForm.elements.namedItem('file').value = '';
        documentForm.querySelector('[data-upload-status]').textContent = '';
      }
      documentForm.dataset.card = key;
      documentForm.dataset.profile = card.profile;
      documentForm.dataset.purchase = card.id;
      documentForm.hidden = false;
      const items = context.documents || [];
      globalThis.ZakazDocuments.renderList(byId('task-documents-list'),items);
      byId('task-documents-count').textContent = items.length ? `(${items.length}${context.documents_next_offset == null ? '' : '+'})` : '';
      byId('task-documents-note').textContent = items.length ? '' : 'Пока нет документов. Здесь можно сохранить договор, приложения, акты и счета.';
      const all = byId('task-documents-all');
      all.onclick=()=>catalog.files({...card,task:id}); all.hidden = false;
    } else {
      byId('task-documents-note').textContent = 'Добавьте закупку в разделе «Закупки», чтобы хранить её договоры и другие документы в карточке.';
    }
  }
  new MutationObserver(()=>updateLink().catch(e=>toast(e.message))).observe(byId('p-key'),{childList:true,subtree:true});
  new MutationObserver(()=>updateLink().catch(e=>toast(e.message))).observe(panel,{attributes:true,attributeFilter:['aria-hidden']});
  const tools={call,dialog,body,open,msg,catalog};
  const brief=installAgents(tools);
  installDiscovery({...tools,brief,bar});
  installRadar({...tools,brief,initial});
  byId('invoke-agent').onclick=()=>{if(state.task)brief({task:state.task});};
  refresh().catch(e=>toast(e.message));
  updateLink().catch(e=>toast(e.message));
})();
