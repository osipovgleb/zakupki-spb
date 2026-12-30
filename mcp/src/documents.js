// Shared by the document vault and the document section inside a task.
(() => {
  'use strict';
  const kinds = {contract:'Договор',annex:'Приложение или допсоглашение',act:'Акт',invoice:'Счёт',other:'Другой документ'};
  const maximum = 20 * 1024 * 1024;
  function size(bytes) {
    const format = new Intl.NumberFormat('ru-RU',{maximumFractionDigits:1});
    return bytes < 1024 ? `${bytes} Б` : bytes < 1048576 ? `${format.format(bytes / 1024)} КБ` : `${format.format(bytes / 1048576)} МБ`;
  }
  function fileUrl(item) {
    return '/contracts/file/' + item.document + '?' + new URLSearchParams({profile:item.profile,id:item.id});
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
      if (!file || !file.size) { status.textContent = 'Выберите непустой файл.'; return; }
      if (file.size > maximum) { status.textContent = 'Размер документа не должен превышать 20 МБ.'; return; }
      const key = {profile:form.dataset.profile,id:form.dataset.purchase};
      const query = new URLSearchParams({...key,filename:file.name,kind:form.elements.namedItem('kind').value});
      button.disabled = true; status.textContent = 'Документ сохраняется…';
      try {
        const response = await fetch('/contracts/upload?' + query, {method:'POST',headers:{'Content-Type':'application/octet-stream'},body:file});
        const value = await response.json().catch(() => ({}));
        if (!response.ok) throw new Error(value.error || (response.status === 413 ? 'Размер документа не должен превышать 20 МБ.' : 'Не удалось сохранить документ.'));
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
