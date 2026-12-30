// Shared by the document vault and the document section inside a task.
(() => {
  'use strict';
  const kinds = {contract:'Договор',annex:'Приложение или допсоглашение',act:'Акт',invoice:'Счёт',other:'Другой документ'};
  const maximum = 1024 * 1024 * 1024;
  function size(bytes) {
    const format = new Intl.NumberFormat('ru-RU',{maximumFractionDigits:1});
    return bytes < 1024 ? `${bytes} Б` : bytes < 1048576 ? `${format.format(bytes / 1024)} КБ` : bytes < maximum ? `${format.format(bytes / 1048576)} МБ` : `${format.format(bytes / maximum)} ГиБ`;
  }
  function fileUrl(item) {
    return '/contracts/file/' + item.document;
  }
  function renderList(list, items) {
    list.replaceChildren();
    for (const item of items) {
      const row = document.createElement('li');
      const link = document.createElement('a');
      link.href = fileUrl(item); link.download = item.filename; link.textContent = item.filename;
      const detail = document.createElement('small');
      detail.textContent = `${kinds[item.kind] || kinds.other} · ${size(item.size_bytes)}`;
      row.append(link,detail); list.append(row);
    }
  }
  function bind(form, onSaved = () => location.reload()) {
    if (form.dataset.uploadBound) return;
    form.dataset.uploadBound = 'true';
    form.addEventListener('submit', async event => {
      event.preventDefault();
      const input = form.elements.namedItem('file');
      const file = input.files[0];
      const status = form.querySelector('[data-upload-status]');
      const button = form.querySelector('button[type=submit]');
      if (button.disabled) return;
      if (!file || !file.size) { status.textContent = 'Выберите непустой файл.'; return; }
      if (file.size > maximum) { status.textContent = 'Размер документа не должен превышать 1 ГиБ.'; return; }
      const key = {profile:form.dataset.profile,id:form.dataset.purchase};
      const query = new URLSearchParams({filename:file.name,kind:form.elements.namedItem('kind').value});
      if (key.profile && key.id) { query.set('profile',key.profile); query.set('id',key.id); }
      button.disabled = true; status.textContent = 'Документ сохраняется…';
      try {
        const response = await fetch('/contracts/upload?' + query, {method:'POST',headers:{'Content-Type':'application/octet-stream'},body:file});
        const value = await response.json().catch(() => ({}));
        if (!response.ok) throw new Error(value.error || (response.status === 413 ? 'Размер документа не должен превышать 1 ГиБ.' : 'Не удалось сохранить документ.'));
        if (form.dataset.profile === key.profile && form.dataset.purchase === key.id) {
          input.value = ''; status.textContent = 'Документ сохранён.';
          await onSaved(value);
        }
      } catch (error) {
        if (form.dataset.profile === key.profile && form.dataset.purchase === key.id) status.textContent = /[А-Яа-яЁё]/.test(error.message) ? error.message : 'Нет связи с хранилищем. Повторите попытку.';
      } finally { button.disabled = false; }
    });
  }
  globalThis.ZakazDocuments = Object.freeze({bind,renderList,fileUrl,kinds,size});
  for (const form of document.querySelectorAll('[data-doc-upload]')) bind(form);
})();
