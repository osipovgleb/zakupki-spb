#!/bin/bash
# Smoke test with disposable application state. Requires the ports of the desktop app to be free.
set -euo pipefail
cd "$(dirname "$0")/.."
bin="$PWD/.local/native/Zakaz SPB.app/Contents/MacOS"
[[ -x "$bin/zakaz-spb" ]] || { echo "Сначала запустите desktop/build-macos.sh" >&2; exit 1; }
testhome=$(mktemp -d "$PWD/.local/native/smoke.XXXXXX")
db="$testhome/Library/Application Support/Zakaz SPB"
url=http://127.0.0.1:18787
pipe="$testhome/lifetime"
mkfifo "$pipe"
stop_app(){
  exec 8>&-
  wait "$pid"
  unset pid
  [[ ! -e "$db/access" ]]
  ! curl -s --connect-timeout 1 "$url/health" > /dev/null
}
cleanup(){
  if [[ -n ${pid:-} ]]; then stop_app; fi
  rm -rf "$testhome"
}
trap cleanup EXIT
start_app(){
  HOME="$testhome" "$bin/zakaz-spb" --services < "$pipe" > "$testhome/state" &
  pid=$!
  exec 8>"$pipe"
  for ((i=0;i<120;i++)); do
    if [[ -s "$testhome/state" ]]; then break; fi
    sleep 0.1
  done
  if [[ $(cat "$testhome/state") != READY || ! -s "$db/access" || ! -s "$db/zakupki.sqlite3" ]]; then
    cat "$testhome/state" "$db/startup.log" >&2
    exit 1
  fi
}
workspace(){
  curl -fsS "$url/workspace/$1" -H "Origin: $url" -H 'Content-Type: application/json' -d "$2"
}
call_tool(){ HOME="$testhome" "$bin/zakupki-mcp" call "$@"; }
# The desktop binary embeds these files. A working page alone can be a stale build.
check_asset(){
  local asset="$1"
  shift
  {
    cat "mcp/src/$1"
    while (( $# > 1 )); do
      shift
      printf '\n'
      cat "mcp/src/$1"
    done
  } > "$testhome/expected"
  curl -fsS "$url/workspace/$asset" > "$testhome/actual"
  cmp -s "$testhome/expected" "$testhome/actual" || {
    echo "Сборка не совпадает с исходниками ($asset). Перезапустите desktop/build-macos.sh." >&2
    return 1
  }
}
start_app
curl -fsS "$url/" | grep -q /workspace/ui.js
for ext in js css; do
  modules=()
  while IFS= read -r file; do
    if [[ "$file" == *."$ext" ]]; then modules+=("$file"); fi
  done < mcp/src/assets.list
  check_asset "ui.$ext" "${modules[@]}"
done
check_asset documents.js documents.js
check_asset i18n/ru.js i18n/ru.js
call_tool agents | jq -e '(.items|length)==1 and .items[0].name=="Главный" and .items[0].main'
curl -fsS -X POST "$url/workspace/settings" -H "Origin: $url" -H 'Content-Type: application/json' -d '{}' | jq -e '.roles==[] and .views==[]'
[[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/mcp") == 401 ]]
[[ $(curl -s -o /dev/null -w '%{http_code}' -X POST http://127.0.0.1:18781/v1/board) == 401 ]]
[[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/workspace/settings" -H 'Origin: https://example.org') == 403 ]]
call_tool board | jq -e '.items==[]'
if [[ -n ${ZAKAZ_TEST_BINARY:-} ]]; then
  HOME="$testhome" ZAKAZ_TEST_ADAPTER="$bin/zakupki-mcp" "$ZAKAZ_TEST_BINARY" --ignored isolated_registration
fi
call_tool kanzo_board | jq -e '.tasks==[]'
# Discover an empty board, link a single saved purchase twice and verify that
# the two views share the same task. This uses only the temporary test home.
curl -fsS "$url/api/projects" -H "Origin: $url" -H 'Content-Type: application/json' -d '{"slug":"pens","name":"Ручки"}' >/dev/null
call_tool kanzo_boards | jq -e '.boards|any(.project=="pens" and .tool=="project_link")'
call_tool card_save '{"id":"123","title":"Ручки","url":"https://example.org/123","revision":0,"stage":"planned","decision":""}' | jq -e '.revision==1'
# Exercise streamed document storage through a restart.
printf 'test\0attachment' > "$testhome/attachment"
document=$(curl -fsS -H "Origin: $url" -H 'Content-Type: application/octet-stream' \
  --data-binary "@$testhome/attachment" "$url/contracts/upload?id=123&filename=test.bin&kind=other" | jq -er .document)
card='{"card":{"id":"123"}}'
call_tool research_enqueue '{"id":"123"}' | jq -e '.phase=="queued" and .created'
call_tool research_enqueue '{"id":"123"}' | jq -e '.phase=="queued" and .created==false'
# Custom fields written by the interface must be available via the read-only MCP tool.
workspace board_field_layout_save '{"board":"research","layout":{"revision":0,"hidden":[],"fields":[{"id":"reply","title":"Ответ поставщика","kind":"date","visible":false}]}}' | jq -e '.revision==1'
workspace board_field_values_save '{"board":"research","record":"123","entry":{"revision":0,"values":{"reply":"2027-02-01"}}}' | jq -e '.revision==1'
# A planned purchase keeps the journal without reappearing on the research board.
call_tool kanzo_boards "$card" | jq -e '.boards|any(.project=="pens" and .linked==false) and any(.kind=="research" and .linked==false) and any(.kind=="primary" and .linked)'
for attempt in 1 2; do
  call_tool project_link '{"id":"123","project":"pens"}' | jq -e '.included'
done
task=$(# A planned purchase keeps the journal without reappearing on the research board.
call_tool kanzo_boards "$card" | jq -er '.boards[]|select(.project=="pens" and .linked)|.task')
for project in pens zakupki; do
  call_tool kanzo_board "$(jq -cn --arg project "$project" '{project:$project}')" | jq -e --argjson task "$task" '[.tasks[].id]==[$task]'
done
call_tool kanzo_board | jq -e --argjson task "$task" '[.tasks[].id]==[$task]'
if [[ ${ZAKAZ_CHECK_REGISTRY:-0} == 1 ]]; then
  HOME="$testhome" "$bin/zakupki-mcp" list | jq '.tools|length'
  call_tool search '{"filters":{"inn":"7802942961"}}' | jq -e '{rows:(.rows|length), fetched:.fetched_utc}'
fi
call_tool role_save '{"name":"Снабжение","prompt":"Проверь сроки","revision":0}' | jq -e '.revision==1'
call_tool agent_save '{"name":"Снабжение","prompt":"Проверь цены","model":"test","options":{"speed":"priority","effort":"low"},"revision":0}' | jq -e '.revision==1'
workspace agent_main '{"name":"Снабжение","revision":1}' | jq -e '.name=="Снабжение"'
# Simulate the desktop bridge recording a task-bound chat in the disposable home.
# This checks journal/board synchronization without sending a turn to Codex.
test_chat(){
  printf 'Authorization: Bearer %s\n' "$(cat "$db/access")" | curl -fsS -H @- \
    -H 'Content-Type: application/json' -d "$1" http://127.0.0.1:18781/v1/chat
}
test_chat "$(jq -cn --argjson task "$task" '{action:"start",task:$task,thread:"bad-run",agent:"Снабжение",model:"test",revision:1,message:"Проверить"}')" >/dev/null
test_chat '{"action":"finish","phase":"error","thread":"bad-run"}' >/dev/null
workspace research_started '{"id":"123","thread":"bad-run"}' | jq -e '.phase=="queued" and .revision==1 and .kanzo_warning!=null'
test_chat "$(jq -cn --argjson task "$task" '{action:"start",task:$task,thread:"smoke",agent:"Снабжение",model:"test",revision:1,message:"Проверить"}')" | jq -e '.thread=="smoke"'
for attempt in 1 2; do
  workspace research_started '{"id":"123","thread":"smoke"}' | jq -e '.phase=="specs" and .revision==2 and .kanzo_warning==null'
done
call_tool kanzo_task "$(jq -cn --argjson task "$task" '{task:$task}')" | jq -e '.task.status=="doing"'
test_chat '{"action":"finish","phase":"ready","thread":"smoke"}' >/dev/null
for op in chat schedule visit_summary visit_read; do
  [[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/workspace/$op" -H "Origin: $url" -H 'Content-Type: application/json' -d '{}') == 404 ]]
done
call_tool view_save '{"name":"В работе","query":"status:doing","revision":0}' | jq -e '.revision==1'
stop_app
: > "$testhome/state"
start_app
curl -fsS "$url/contracts/file/$document" | cmp "$testhome/attachment" -
call_tool roles | jq -e '.items[0].prompt=="Проверь сроки"'
call_tool board_field_values '{"board":"research","records":["123"]}' | jq -e '.fields[0].visible==false and .entries["123"].values.reply=="2027-02-01"'
call_tool agent_get '{"name":"Снабжение","revision":1}' | jq -e '.options=={"speed":"priority","effort":"low"} and .prompt=="Проверь цены"'
call_tool agents | jq -e '[.items[]|select(.main)|.name]==["Снабжение"]'
call_tool views | jq -e '.items[0].query=="status:doing"'
item=$(call_tool tender_item '{"id":"123","line":"ink","title":"Чернила","unit":"шт","quantity":"2","unit_kopecks":100,"revision":0}')
jq -e '.price_kopecks==200 and .task>0 and .kanzo_warning==null' <<< "$item"
call_tool personal_task '{"id":"123","key":"colour","text":"Уточнить цвет","blocking":true}' | jq -e '.note>0'
call_tool research_get '{"id":"123"}' | jq -e '.waiting and .events[0].kind=="question" and (.events|any(.kind=="chat_ready")) and .personal_tasks[0].text=="Уточнить цвет" and .related_purchases[0].price_kopecks==200 and .placements[0].status=="doing"'
call_tool workspace_search '{"kind":"purchases","on_purchases_board":true,"query":"Ручки"}' | jq -e '.purchases.items|any(.title=="Чернила")'
workspace archive_list '{}' | jq -e '.items==[]'
call_tool research_decline '{"id":"123","revision":3,"reason":"Цена выше лимита. Пересмотреть при изменении цены."}' | jq -e '.archived'
workspace archive_list '{}' | jq -e '.items|length==2'
call_tool kanzo_board '{"project":"pens"}' | jq -e '.tasks==[]'
call_tool kanzo_board '{"project":"zakupki"}' | jq -e '.tasks==[]'
stop_app
# Only the disposable test home is ever passed to offline data management.
[[ "$testhome" == "$PWD/.local/native/smoke."* && -f "$db/zakupki.sqlite3" ]]
HOME="$testhome" "$bin/zakupki-store" --clear-local <<'JSON'
{"keys":["agents"],"stamp":1}
JSON
[[ -s "$db/backup-1/zakupki.sqlite3" ]]
: > "$testhome/state"
start_app
call_tool agents | jq -e '.items==[]'
call_tool roles | jq -e '.items[0].name=="Снабжение"'
stop_app
HOME="$testhome" "$bin/zakupki-store" --clear-local <<'JSON'
{"keys":["schedules","chats","agents","roles","files","work","projects","views","research","documents","cards","prices","feedback","registry","feed","excluded_tenders","board_fields","knowledge","notes"],"stamp":2}
JSON
[[ -s "$db/backup-2/zakupki.sqlite3" && -d "$db/backup-2/kanzo" ]]
: > "$testhome/state"
start_app
call_tool roles | jq -e '.items==[]'
call_tool views | jq -e '.items==[]'
call_tool board_field_values '{"board":"research","records":["123"]}' | jq -e '.fields==[] and .entries=={}'
call_tool kanzo_board | jq -e '.tasks==[]'
stop_app
echo "OK: app lifecycle, authorization, database persistence, cleanup, Kanzo and MCP"
