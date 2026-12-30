
// Zakaz locale adapter. Appended to the upstream client by our gateway.
// It uses capabilities, never a version number or source-code replacements.
(() => {
  "use strict";
  // Preserve the incoming route before Kanzo restores the last project hash.
  globalThis.ZakazOpenFeed = !globalThis.location?.hash && !globalThis.location?.search;
  globalThis.ZakazOpenResearch = /^#all\/(?:\d+\/)?research$/.test(globalThis.location?.hash);
  const locale = globalThis.ZakazLocale;
  if (!locale) return;
  document.documentElement.lang = "ru";

  // This runs before the client's initial asynchronous board load. Only static
  // UI is translated here; subsequent observers are restricted to UI controls.
  const content = "script,style,textarea,input,.card,.md,#nav .name,#header h1,#p-comments,#p-waits-links,#p-blocks,#search-results";
  const translateStatic = () => {
    for (const element of document.body.querySelectorAll("*")) {
      if (element.closest(content)) continue;
      for (const attr of ["title", "aria-label", "placeholder"]) {
        const value = element.getAttribute(attr);
        if (Object.prototype.hasOwnProperty.call(locale.messages, value)) element.setAttribute(attr, locale.tr(value));
      }
    }
    // Inputs keep their values, but their labels are part of the interface.
    for (const element of document.querySelectorAll("input,textarea,#p-desc-view")) {
      for (const attr of ["title", "aria-label", "placeholder"]) {
        const value = element.getAttribute(attr);
        if (Object.prototype.hasOwnProperty.call(locale.messages, value)) element.setAttribute(attr, locale.tr(value));
      }
    }
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (node.parentElement.closest(content)) continue;
      const key = node.textContent.trim();
      if (Object.prototype.hasOwnProperty.call(locale.messages, key)) node.textContent = node.textContent.replace(key, locale.tr(key));
    }
  };

  // Function declarations are shared with the upstream classic script. Keep
  // each hook optional so unrelated additions in Kanzo need no new patch.
  if (typeof tr === "function") tr = locale.tr;
  if (typeof plural === "function") plural = locale.plural;
  if (typeof ago === "function") ago = locale.ago;
  if (typeof DICT !== "undefined") DICT = locale.messages;
  if (typeof timeEl === "function") {
    const original = timeEl;
    timeEl = ts => {
      const element = original(ts);
      element.title = locale.fullTime(ts);
      return element;
    };
  }
  if (typeof toast === "function") {
    const original = toast;
    toast = message => {
      const value = String(message), translated = locale.text(value);
      original(translated !== value ? translated : locale.error(value));
    };
  }
  if (typeof ask === "function") {
    const original = ask;
    ask = (message, ...args) => original(locale.text(message), ...args);
  }
  if (typeof loadWhatsNew === "function") loadWhatsNew = async () => {
    const notes = document.getElementById("whats-new");
    if (notes) notes.textContent = locale.tr("The original release notes are available under All releases.");
  };
  if (typeof api === "function" && typeof NEW_TITLE === "string") {
    const original = api;
    api = (method, path, body, ...args) => {
      // Translate only the generated draft title, before the user has typed.
      if (method === "POST" && path === "/tasks" && body?.title === NEW_TITLE) body = {...body, title: locale.tr(NEW_TITLE)};
      return original(method, path, body, ...args);
    };
  }

  const translateControls = () => {
    for (const option of document.querySelectorAll("#p-status option,#bulk-status option")) {
      const label = option.dataset.boardTitle || locale.tr(option.value || option.textContent.trim());
      if (option.textContent !== label) option.textContent = label;
    }
    const count = document.getElementById("bulk-count");
    if (count) {
      const label = locale.text(count.textContent);
      if (count.textContent !== label) count.textContent = label;
    }
    if (document.getElementById("list-group")?.value === "status") {
      for (const heading of document.querySelectorAll("#list h2")) {
        const node = [...heading.childNodes].find(node => node.nodeType === Node.TEXT_NODE);
        if (node) {
          const key = node.textContent.trim(), label = locale.tr(key);
          if (key !== label) node.textContent = node.textContent.replace(key, label);
        }
      }
    }
    for (const element of document.querySelectorAll("#columns .waits,#list .waits")) {
      for (const node of element.childNodes) {
        if (node.nodeType !== Node.TEXT_NODE) continue;
        const label = locale.text(node.textContent);
        if (node.textContent !== label) node.textContent = label;
      }
    }
    for (const element of document.querySelectorAll("#sync-error,#network-error")) {
      if (!element.textContent) continue;
      const label = locale.error(element.textContent);
      if (element.textContent !== label) element.textContent = label;
    }
    // This application has one interface language. Do not advertise a choice
    // which the Russian procurement forms cannot honour.
    for (const select of document.querySelectorAll('select[aria-label="Language"],select[aria-label="Язык"]')) {
      if (select.dataset.zakazLocale) continue;
      select.replaceChildren(new Option("Русский", "ru", true, true));
      select.disabled = true;
      select.dataset.zakazLocale = "ru";
    }
  };
  translateStatic();
  translateControls();

  // A previously saved upstream language can load its dictionary later. Only
  // restore the UI dictionary here; never walk newly loaded user content.
  if (typeof walkStatic === "function") walkStatic = () => {
    if (typeof DICT !== "undefined") DICT = locale.messages;
    document.documentElement.lang = "ru";
    translateControls();
  };
  const observer = new MutationObserver(translateControls);
  for (const id of ["p-status", "bulk-status", "bulk-count", "columns", "list", "sync-error", "network-error"]) {
    const element = document.getElementById(id);
    if (element) observer.observe(element, {childList: true, subtree: true, characterData: true});
  }
  document.getElementById("list-group")?.addEventListener("change", translateControls);
})();
