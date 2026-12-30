// Run against whichever Kanzo version is currently served, without a snapshot.
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {resolve} = require('node:path');
const vm = require('node:vm');

const context = vm.createContext({Intl, Date});
vm.runInContext(readFileSync(resolve(__dirname, '../src/i18n/ru.js'), 'utf8'), context);
const locale = context.ZakazLocale;
const has = key => Object.prototype.hasOwnProperty.call(locale.messages, key);
test('board navigation and saved filter cards use the workspace labels',()=>{
  assert.equal(locale.tr('All projects'),'Все доски');
  assert.match(readFileSync(resolve(__dirname,'../src/ui.js'),'utf8'),/id="add-view"[^>]*>Карточка</);
});

test('Russian counts include teens, compound numbers, zero and decimals', () => {
  for (const [n, expected] of [[0, '0 задач'], [1, '1 задача'], [2, '2 задачи'], [5, '5 задач'], [11, '11 задач'], [14, '14 задач'], [21, '21 задача'], [22, '22 задачи'], [101, '101 задача'], [1.5, '1,5 задачи']]) {
    assert.equal(locale.plural(n, 'task'), expected);
  }
  assert.equal(locale.plural(2, 'open task'), '2 открытые задачи');
  assert.equal(locale.plural(11, 'comment'), '11 комментариев');
});

test('translations preserve every interpolation argument', () => {
  const slots = value => [...new Set(value.match(/\{\d+\}/g) || [])].sort();
  for (const [key, value] of Object.entries(locale.messages)) {
    assert.deepEqual(slots(value), slots(key), key);
    assert.ok(value.trim(), key);
  }
  assert.equal(locale.tr('Copy {0}', 'New task'), 'Копировать New task');
  assert.equal(locale.text('2 selected'), 'Выбрано: 2');
  assert.equal(locale.text('Waits on #1, #2'), 'Ожидает выполнения: #1, #2');
  assert.equal(locale.text('Delete 1 задача, with comments and images? This cannot be undone.'), 'Удалить выбранные задачи (1 задача), включая комментарии и изображения? Это действие нельзя отменить.');
  assert.equal(locale.tr('Supplier project name'), 'Supplier project name');
});

test('timestamps use Moscow time even across midnight and UTC offsets', () => {
  assert.equal(locale.fullTime('2026-12-31 22:30:00'), '01.01.2027, 01:30 (МСК)');
  assert.equal(locale.fullTime('2027-01-01T03:30:00+05:00'), '01.01.2027, 01:30 (МСК)');
  assert.equal(locale.fullTime('unknown'), 'unknown');
});

test('errors explain validation failures and retain Russian server messages', () => {
  assert.equal(locale.error('task title is empty'), 'Укажите название задачи.');
  assert.equal(locale.error('project office already exists'), 'Проект office уже существует.');
  assert.equal(locale.error('project канцелярия already exists'), 'Проект канцелярия уже существует.');
  assert.equal(locale.error('Проверьте сумму в рублях'), 'Проверьте сумму в рублях');
  assert.match(locale.error('Failed to fetch'), /связаться с сервером/);
});

test('dictionary covers the running Kanzo client and static UI', async () => {
  const base = process.env.KANZO_BASE_URL || `http://127.0.0.1:${process.env.MCP_PORT || 8787}`;
  const get = async path => {
    const response = await fetch(base + path);
    assert.equal(response.status, 200, path);
    return response.text();
  };
  const [html, servedApp, chinese] = await Promise.all([get('/'), get('/app.js'), get('/i18n/zh-cn.js')]);
  assert.ok(html.includes('/workspace/i18n/ru.js'), 'gateway serves the Russian dictionary');
  assert.ok(html.indexOf('/workspace/i18n/ru.js') < html.indexOf('src="/app.js"'), 'dictionary loads before the client');
  assert.ok(servedApp.includes('// Zakaz locale adapter.'), 'gateway installs the locale adapter');
  const app = servedApp.split('// Zakaz locale adapter.')[0];
  const missing = new Set();
  const check = key => { if (!has(key)) missing.add(key); };
  // The existing upstream dictionary is a useful extra inventory, not a version pin.
  const reference = vm.createContext({});
  vm.runInContext(chinese + '\n;globalThis.keys = Object.keys(ZH_CN);', reference);
  reference.keys.forEach(check);
  for (const match of app.matchAll(/\btr\(\s*((?:"(?:[^"\\]|\\.)*")|(?:'(?:[^'\\]|\\.)*')|(?:`[^`]*`))/g)) {
    if (!match[1].includes('${')) check(vm.runInNewContext(match[1]));
  }
  const decode = value => value.replace(/&amp;/g, '&').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>');
  const markup = html.replace(/<(script|style)\b[^>]*>[\s\S]*?<\/\1>/gi, '');
  for (const match of markup.matchAll(/(?:title|aria-label|placeholder)="([^"]*)"/g)) {
    const key = decode(match[1]).trim();
    if (/[A-Za-z]/.test(key) && !/^https?:\/\//.test(key)) check(key);
  }
  for (const match of markup.matchAll(/>([^<>]+)</g)) {
    const key = decode(match[1]).trim();
    if (/[A-Za-z]/.test(key) && !/^(Kanzo|GitHub|GitLab|P[0-3])$/.test(key)) check(key);
  }
  assert.deepEqual([...missing].sort(), [], 'Add new upstream UI strings to mcp/src/i18n/ru.js');
});
