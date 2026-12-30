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
      detail.textContent = [item.kind!=='other'&&kinds[item.kind],size(item.size_bytes)].filter(Boolean).join(' · ');
      row.append(link,detail); list.append(row);
    }
  }
  function extension(file) {
    const dot=file.name.lastIndexOf('.');
    return dot>0&&dot<file.name.length-1?file.name.slice(dot):'';
  }
  function nameOf(file) {
    return file.name.slice(0,file.name.length-extension(file).length);
  }
  async function upload(file,{title,purchase,kind='other'}={}) {
    if(!file?.size)throw new Error('Выберите непустой файл.');
    if(file.size>maximum)throw new Error('Размер документа не должен превышать 1 ГиБ.');
    const name=title?.trim(), suffix=extension(file);
    if(title!=null&&!name)throw new Error('Укажите название документа.');
    const filename=name?(name.toLowerCase().endsWith(suffix.toLowerCase())?name:name+suffix):file.name;
    const query=new URLSearchParams({filename,kind});
    if(purchase)query.set('id',purchase);
    let response;
    try{
      response=await fetch('/contracts/upload?'+query,{method:'POST',headers:{'Content-Type':'application/octet-stream'},body:file});
    }catch{throw new Error('Нет связи с хранилищем. Повторите попытку.');}
    const value=await response.json().catch(()=>({}));
    if(!response.ok)throw new Error(value.error||(response.status===413?'Размер документа не должен превышать 1 ГиБ.':'Не удалось сохранить документ.'));
    return value;
  }
  function bindDrop(area,accept,onFile,onMany) {
    const files=event=>Array.from(event.dataTransfer?.types||[]).includes('Files');
    area.addEventListener('dragover',event=>{
      if(!files(event)||!accept(event))return;
      event.preventDefault();event.stopPropagation();
      event.dataTransfer.dropEffect='copy';
      area.classList.add('document-drop-active');
    });
    area.addEventListener('dragleave',event=>{
      if(!area.contains(event.relatedTarget))area.classList.remove('document-drop-active');
    });
    area.addEventListener('drop',event=>{
      area.classList.remove('document-drop-active');
      if(!files(event)||!accept(event))return;
      event.preventDefault();event.stopPropagation();
      const picked=event.dataTransfer.files;
      if(picked.length===1)onFile(picked[0]);
      else if(picked.length>1)onMany();
    });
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
      const purchase = form.dataset.purchase;
      button.disabled = true; status.textContent = 'Документ сохраняется…';
      try {
        const value=await upload(file,{purchase,kind:form.elements.namedItem('kind')?.value});
        if (form.dataset.purchase === purchase) {
          input.value = ''; status.textContent = 'Документ сохранён.';
          await onSaved(value);
        }
      } catch (error) {
        if (form.dataset.purchase === purchase) status.textContent = /[А-Яа-яЁё]/.test(error.message) ? error.message : 'Нет связи с хранилищем. Повторите попытку.';
      } finally { button.disabled = false; }
    });
  }
  globalThis.ZakazDocuments = Object.freeze({bind,bindDrop,upload,nameOf,renderList,fileUrl,kinds,size});
  for (const form of document.querySelectorAll('[data-doc-upload]')) bind(form);
})();
