// Read-only preview with in-memory fixtures. It never forwards API requests.
// node mcp/tests/preview.js; stop with Ctrl-C. No database or files are written.
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');

async function main() {
  const base = process.env.KANZO_BASE_URL || `http://127.0.0.1:${process.env.MCP_PORT || 8787}`;
  const assets = new Map();
  await Promise.all(['/', '/app.js', '/i18n/zh-cn.js', '/logo.png', '/icon.png', '/manifest.webmanifest'].map(async route => {
    const response = await fetch(base + route);
    if (!response.ok) throw new Error(`Cannot read preview asset ${route}: ${response.status}`);
    assets.set(route, {type: response.headers.get('content-type'), body: Buffer.from(await response.arrayBuffer())});
  }));
  for (const [route, file] of [['/workspace/ui.js', 'ui.js'], ['/workspace/documents.js', 'documents.js'], ['/workspace/ui.css', 'ui.css'], ['/workspace/i18n/ru.js', 'i18n/ru.js']]) {
    assets.set(route, {type: route.endsWith('.css') ? 'text/css' : 'text/javascript', body: fs.readFileSync(path.resolve(__dirname, '../src', file))});
  }
  assets.set('/workspace/mascotkit.js', {type:'text/javascript',
    body:require('node:zlib').gunzipSync(fs.readFileSync(path.resolve(__dirname,'../src/mascotkit.js.gz')))});
  for (const file of ['work.js','portraits.js','team.js','registry.js','feed-table.js','catalog.js','agents.js','registry.css','catalog.css','agents.css','team.css','mascots.css']) {
    const suffix=file.split('.')[1];
    const asset=assets.get('/workspace/ui.' + suffix);
    const addition=fs.readFileSync(path.resolve(__dirname, '../src/' + file));
    asset.body=Buffer.concat(suffix==='js'?[addition, Buffer.from('\n'), asset.body]:[asset.body, Buffer.from('\n'), addition]);
  }
  for(const suffix of ['js','css']){
    const asset=assets.get('/workspace/ui.'+suffix);
    asset.body=Buffer.concat([fs.readFileSync(path.resolve(__dirname,'../src/radar.'+suffix)),Buffer.from('\n'),asset.body]);
  }
  assets.get('/app.js').body = Buffer.from(assets.get('/app.js').body.toString().split('// Zakaz locale adapter.')[0] + '\n' + fs.readFileSync(path.resolve(__dirname, '../src/i18n/kanzo.js'), 'utf8'));
  const statuses = ['backlog', 'todo', 'doing', 'review', 'done'];
  const tasks = statuses.map((status, i) => ({id: i + 1, project: 'preview', title: i === 1 ? 'New task' : `Проверка перевода: ${status}`, description: 'Settings\n\nUser-authored text stays unchanged.', tags: ['todo'], status, position: i, human: false, priority: 1, url: '', comments: 1, created_at: '2026-12-31T22:30:00Z', updated_at: '2026-12-31T22:30:00Z', ...(i === 1 ? {waiting_on: [1]} : {})}));
  const projects = [{id: 1, slug: 'preview', name: 'Settings', repos: [], repo_urls: [], color: 'green', open: 4, total: 5, created_at: tasks[0].created_at}];
  const board = {changes: 'preview', done_hidden: 0, events_kept: 1000, hidden_properties: [], projects, statuses, tasks, version: 'preview'};
  if(process.env.EMPTY_BOARD) { board.projects=[]; board.tasks=[]; }
  const server = http.createServer((request, response) => {
    const url = new URL(request.url, 'http://127.0.0.1');
    const json = (value, status = 200) => {
      response.writeHead(status, {'content-type': 'application/json', 'cache-control': 'no-store'});
      response.end(JSON.stringify(value));
    };
    if(url.pathname==='/workspace/work_board')return json({links:[],moves:[]});
    if(['/workspace/research_board','/workspace/purchase_groups'].includes(url.pathname))return json({items:[]});
    if(['/workspace/notes_board','/workspace/notes_search'].includes(url.pathname))return json({items:[],next_offset:null});
    if(url.pathname==='/workspace/knowledge_get')return json({items:[],next_offset:null});
    if(url.pathname==='/workspace/visit_summary')return json({cursor:0,items:[]});
    if(url.pathname==='/workspace/registry_columns')return json({fields:[],rows:{}});
    if(url.pathname==='/workspace/registry_progress')return json({});
    if(url.pathname==='/workspace/feed_read'||url.pathname==='/workspace/feed_status')return json({minutes:0,revision:0,target:20,data:{rows:[],total:0,pages:0}});
    if (request.method === 'POST' && url.pathname === '/workspace/workspace_search') {
      const page={items:[],next_offset:null};
      return json({purchases:page,contracts:page,suppliers:page,prices:page});
    }
    if (request.method === 'POST' && url.pathname === '/workspace/agents')return json({items:[]});
    if (request.method === 'POST' && url.pathname === '/workspace/pick')return json({
      rows:[{id:'123',title:'Поставка бумаги для офиса',customer:'Учебный центр · пример',offer_count:0,deadline:'2027-02-12T14:00',max_sum:'99000.00',detail_url:'https://example.org/123'}],
      shown:1,matched:1,all_pages_read:true,unique_seen:1
    });
    if (request.method === 'POST' && url.pathname === '/workspace/profiles')return json({items:[],next_offset:null});
    if (request.method === 'POST' && url.pathname === '/workspace/settings') return json({roles: [], views: [], configured: false});
    if (request.method === 'POST' && url.pathname === '/workspace/task_context') return json({card: null, runs: []});
    if (request.method !== 'GET') return json({error: 'Forbidden'}, 403);
    if (url.pathname === '/preview-language.js') {
      response.writeHead(200, {'content-type': 'text/javascript'});
      response.end(`localStorage.setItem('kanzo.lang', ${JSON.stringify(url.searchParams.get('language') === 'zh-cn' ? 'zh-cn' : 'en')});`);
      return;
    }
    if (url.pathname === '/api/board') return json(board);
    if (url.pathname === '/api/changes') return json({changes: 'preview', guests: null, joined: null});
    if (url.pathname === '/api/projects') return json({changes: 'preview', projects});
    if (url.pathname === '/api/search') return json(tasks);
    if (url.pathname === '/api/update') return json({current: 'preview', available: null});
    if (url.pathname === '/api/sync') return json({remote: null});
    if (url.pathname === '/api/network') return json({state: 'private', addresses: [], guests: [], joined: null});
    if (/^\/api\/tasks\/\d+$/.test(url.pathname)) {
      const task = tasks.find(task => task.id === Number(url.pathname.split('/').pop()));
      return task ? json({task, comments: [{id: 1, task_id: task.id, author: 'me', body: 'New task\n\nSettings', created_at: task.created_at}], images: [], waits_on: [], blocks: []}) : json({error: 'no task'}, 404);
    }
    const asset = assets.get(url.pathname);
    if (!asset) return json({error: 'not found'}, 404);
    response.writeHead(200, {'content-type': asset.type, 'cache-control': 'no-store'});
    const language = url.searchParams.get('language');
    response.end(url.pathname === '/' && ['en', 'zh-cn'].includes(language)
      ? asset.body.toString().replace('</head>', `<script src="/preview-language.js?language=${language}"></script></head>`)
      : asset.body);
  });
  server.listen(0, '127.0.0.1', () => console.log(`Read-only localization preview: http://127.0.0.1:${server.address().port}/`));
}
main().catch(error => { console.error(error.message); process.exitCode = 1; });
