// UI glue for the Kanzo 0.4.3 browser client.
(() => {
  "use strict";
  // Network notifications are unavailable on this internal board.
  offered = true;
  const initial=!location.hash&&!location.search;
  const byId = id => document.getElementById(id);
  const newBoardForm = byId('new-project');
  newBoardForm?.querySelector(':scope > p')?.remove();
  newBoardForm?.querySelector('input[name="repo"]')?.remove();
  // The bundled Kanzo version is managed by the application build.
  const settingsButton = byId('settings');
  settingsButton.removeEventListener('click', toggleSettingsMenu);
  settingsButton.addEventListener('click', () => openSettings());
  settingsButton.setAttribute('aria-haspopup', 'dialog');
  settingsButton.setAttribute('aria-controls', 'settings-dialog');
  document.querySelectorAll('#settings-nav [data-section="sync"], #settings-nav [data-section="about"]')
    .forEach(tab => tab.remove());
  const node = (tag, text) => {
    const el = document.createElement(tag);
    el.textContent = text;
    return el;
  };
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
  const boardSettings=document.querySelector('.settings-pane[data-section="board"]');
  for(const selector of ['select:not([id])','#settings-theme','#settings-notify']){
    boardSettings.querySelector(selector)?.closest('.setting')?.querySelector('.text > span')?.remove();
  }
  const backlog=byId('settings-backlog')?.closest('.setting');
  if(backlog)backlog.hidden=true;
  const legacy=boardSettings.querySelectorAll(':scope > h3');
  legacy[1]?.nextElementSibling?.remove();
  legacy[1]?.remove();
  legacy[0]?.remove();
  boardSettings.querySelectorAll('[data-property]').forEach(control=>control.closest('.setting')?.remove());
  const boardFields=installBoardFields(call);
  const kanzoHeader=renderHeader;
  isHumanOnly=()=>false;
  renderHeader=()=>{
    kanzoHeader();
    byId('new-task').hidden=byId('human-only').hidden=true;
  };
  function filePicker(input) {
    const name = el('span', {class:'file-name'});
    input.addEventListener('change', () => {
      name.textContent = input.files[0]?.name || '';
      name.title = name.textContent;
    });
    return el('span', {class:'file-picker'}, el('span', {class:'btn'}, 'Выбрать файл'), name, input);
  }
  const actions = node('div','');
  actions.id = 'task-tools';
  actions.innerHTML = '<button class="btn primary" id="invoke-agent">Поручить агенту</button><button class="btn" id="edit-purchase" hidden>Решение и результат</button>';
  byId('p-title').after(actions);
  const documents = node('section','');
  documents.id = 'task-documents'; documents.className = 'section';
  documents.hidden = true;
  documents.innerHTML = '<h3>Договоры и документы <span class="count" id="task-documents-count"></span></h3><p id="task-documents-note"></p><ul id="task-documents-list" class="document-list"></ul><button class="btn" id="task-documents-all">Все документы</button><form id="task-document-upload" method="post" action="/contracts/upload" data-doc-upload><label>Тип документа<select class="field" name="kind"></select></label><label>Файл до 1 ГиБ<input type="file" name="file" required></label><button class="btn primary" type="submit">Прикрепить документ</button><p data-upload-status role="status"></p></form>';
  byId('p-comments').closest('.section').before(documents);
  const documentForm = byId('task-document-upload');
  const documentFile = documentForm.elements.namedItem('file');
  documentFile.parentElement.append(filePicker(documentFile));
  for (const [value,label] of Object.entries(globalThis.ZakazDocuments.kinds)) documentForm.elements.namedItem('kind').add(new Option(label,value));
  const dialog = node('dialog','');
  dialog.id = 'purchase-dialog';
  dialog.className = 'dialog-window';
  dialog.setAttribute('aria-labelledby', 'purchase-heading');
  dialog.innerHTML = '<div class="settings-head p-head"><h2 id="purchase-heading"></h2><button type="button" class="ghost" aria-label="Закрыть"></button></div><div id="purchase-body"></div><div id="purchase-message" role="status"></div>';
  dialog.querySelector('button').append(icon('close'));
  document.body.append(dialog);
  dialog.querySelector('button').onclick = () => dialog.close();
  dialog.addEventListener('keydown', e => e.stopPropagation());
  const body = byId('purchase-body');
  const msg = s => byId('purchase-message').textContent = s;
  function open(label) {
    byId('purchase-heading').textContent = label;
    body.replaceChildren(); msg(''); dialog.scrollTop=0;
    if (!dialog.open) dialog.showModal();
  }
  const link=byId('edit-purchase');
  const panel=byId('panel');
  let documentRequest = 0;
  const catalog=installCatalog({call,dialog,body,open,msg,updateLink,filePicker,boardFields});
  globalThis.ZakazDocuments.bind(documentForm, async () => {await updateLink();await catalog.list();});
  async function updateLink(){
    const request = ++documentRequest;
    const id=state.task;
    link.hidden=true;
    documents.hidden = true;
    if(!id)return;
    const context=await call('task_context',{task:id});
    if (id !== state.task || request !== documentRequest) return;
    const {card}=context;
    panel.classList.toggle('purchase-task',Boolean(card));
    if(card){
      link.onclick=()=>catalog.edit({...card,task:id});
      link.hidden=false;
      const key = String(card.id);
      if (documentForm.dataset.card !== key) {
        documentFile.value = '';
        documentForm.querySelector('[data-upload-status]').textContent = '';
      }
      documentForm.dataset.card = key;
      documentForm.dataset.purchase = card.id;
      documents.hidden = false;
      const items = context.documents || [];
      globalThis.ZakazDocuments.renderList(byId('task-documents-list'),items);
      byId('task-documents-count').textContent = items.length ? `(${items.length}${context.documents_next_offset == null ? '' : '+'})` : '';
      byId('task-documents-note').textContent = items.length ? '' : 'Пока нет документов. Здесь можно сохранить договор, приложения, акты и счета.';
      byId('task-documents-all').onclick=()=>catalog.files({...card,task:id});
    }
  }
  new MutationObserver(()=>updateLink().catch(e=>toast(e.message))).observe(byId('p-key'),{childList:true,subtree:true});
  new MutationObserver(()=>updateLink().catch(e=>toast(e.message))).observe(panel,{attributes:true,attributeFilter:['aria-hidden']});
  const tools={call,dialog,body,open,msg,catalog,filePicker,boardFields};
  const brief=installAgents(tools);
  installRadar({...tools,brief,initial});
  byId('invoke-agent').onclick=()=>{if(state.task)brief({task:state.task});};
  updateLink().catch(e=>toast(e.message));
})();
