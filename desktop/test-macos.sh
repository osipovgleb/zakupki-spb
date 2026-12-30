#!/bin/bash
# Smoke test with disposable application state. Requires the ports of the desktop app to be free.
set -euo pipefail
cd "$(dirname "$0")/.."
bin="$PWD/.local/native/Zakaz SPB.app/Contents/MacOS"
[[ -x "$bin/zakaz-spb" ]] || { echo "Сначала запустите desktop/build-macos.sh" >&2; exit 1; }
plutil -extract NSMicrophoneUsageDescription raw "$bin/../Info.plist" >/dev/null
for model in en-ru-uk.tzf silero_vad.onnx; do
  test -s "$bin/../Resources/TinyASR/$model"
done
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
mcp(){ HOME="$testhome" "$bin/zakupki-mcp" "$@"; }
call_tool(){ mcp kanban call "$@"; }
registry_tool(){ mcp registry call "$@"; }
must_fail(){
  if "$@" >"$testhome/unexpected" 2>&1; then
    echo "Команда неожиданно выполнена: $1 $2" >&2
    exit 1
  fi
}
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
for part in kanban registry; do
  [[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/mcp/$part") == 401 ]]
  mcp "$part" list > "$testhome/$part.json"
done
[[ $(printf 'Authorization: Bearer %s\n' "$(cat "$db/access")" | curl -s -H @- -o /dev/null -w '%{http_code}' -X POST "$url/mcp") == 404 ]]
must_fail mcp list
must_fail mcp stdio
must_fail registry_tool board
must_fail call_tool search
jq -e '.tools | any(.name=="board") and all(.name!="search" and .name!="research_decline")' "$testhome/kanban.json"
jq -e '.tools | any(.name=="search") and all(.name!="board")' "$testhome/registry.json"
registry_tool feed_status | jq -e '.refreshing==false'
registry_tool feed_configure '{"revision":0,"minutes":0}' | jq -e '.minutes==0'
must_fail registry_tool feed_configure '{"revision":0,"minutes":10}'
registry_tool feed_read | jq -e '.data==null and .excluded==[] and .next_offset==null'
registry_tool registry_columns '{"columns":[]}' | jq -e '.fields==[]'
registry_tool registry_progress | jq -e '.version==0'
registry_tool detail_cached '{"id":"987"}' | jq -e '.id=="987" and .excluded==false'
[[ $(curl -s -o /dev/null -w '%{http_code}' -X POST http://127.0.0.1:18781/v1/board) == 401 ]]
[[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/workspace/settings" -H 'Origin: https://example.org') == 403 ]]
call_tool board | jq -e '.items==[]'
if [[ -n ${ZAKAZ_TEST_BINARY:-} ]]; then
  HOME="$testhome" ZAKAZ_TEST_ADAPTER="$bin/zakupki-mcp" "$ZAKAZ_TEST_BINARY" --ignored isolated_registration
fi
call_tool kanzo_board | jq -e '.tasks==[]'
# Discover an empty board, link a single saved purchase twice and verify that
# the two views share the same task. This uses only the temporary test home.
call_tool kanzo_project_create '{"project":"pens","name":"Ручки"}' | jq -e '.slug=="pens"'
call_tool kanzo_project_update '{"project":"pens","name":"Канцелярия"}' | jq -e '.name=="Канцелярия"'
call_tool kanzo_project_move '{"project":"pens"}' | jq -e '.slug=="pens"'
must_fail call_tool kanzo_project_delete '{"project":"zakupki"}'
test_task=$(call_tool kanzo_task_create '{"project":"pens","title":"Проверить цвет"}' | jq -er .id)
call_tool kanzo_task_move "{\"task\":$test_task,\"status\":\"doing\"}" | jq -e '.status=="doing"'
comment=$(call_tool kanzo_update "$(jq -cn --argjson task "$test_task" '{task:$task,priority:"1",tags:["ручки"],comment:"Проверено"}')" | jq -er '.comments[0].id')
call_tool kanzo_comment_delete "$(jq -cn --argjson task "$test_task" --argjson comment "$comment" '{task:$task,comment:$comment}')" | jq -e '.body=="MCP · Проверено"'
call_tool kanzo_task_delete "{\"task\":$test_task}" | jq -e '.status=="doing"'
call_tool kanzo_boards | jq -e '.boards|any(.project=="pens" and .tool=="project_link")'
call_tool card_save '{"id":"123","title":"Ручки","url":"https://example.org/123","revision":0,"stage":"inbox","decision":""}' | jq -e '.revision==1'
workspace purchase_save '{"id":"123","title":"Ручки","url":"https://example.org/123","revision":1,"stage":"planned","decision":"","decision_url":"","summary":"","evidence_url":"","revenue":"","cost":"","actor":{"kind":"agent"}}' | jq -e '.revision==2'
call_tool card_history '{"id":"123"}' | jq -e '.changes[0].actor.kind=="ui" and .changes[0].previous_stage=="inbox" and .changes[1].actor.kind=="mcp"'
# Exercise streamed document storage through a restart.
printf 'test\0attachment' > "$testhome/attachment"
document=$(curl -fsS -H "Origin: $url" -H 'Content-Type: application/octet-stream' \
  --data-binary "@$testhome/attachment" "$url/contracts/upload?id=123&filename=test.bin&kind=other" | jq -er .document)
# Notes, documents and versions must be consistent between the web editor and MCP.
call_tool document_link "$(jq -cn --argjson doc "$document" '{document:$doc,revision:1}')" | jq -e '.id==null and .revision==2 and (has("profile")|not)'
call_tool document_link "$(jq -cn --argjson doc "$document" '{document:$doc,revision:2,id:"123"}')" | jq -e '.id=="123" and .revision==3'
call_tool knowledge_save '{"revision":0,"title":"Печать","code":"print","description":"Пачки"}' | jq -e '.revision==1'
workspace knowledge_get '{"code":"print"}' | jq -e '.items[0].description=="Пачки"'
note=$(call_tool note_save '{"revision":0,"text":"Срок","state":"inbox","purchases":[{"id":"123"}]}' | jq -er .note)
call_tool notes_board '{"id":"123"}' | jq -e '.items[0].purchases[0].id=="123" and (.items[0].purchases[0]|has("profile")|not)'
must_fail call_tool note_move "$(jq -cn --argjson note "$note" '{items:[{note:$note,revision:1}],state:"done"}')"
call_tool note_move "$(jq -cn --argjson note "$note" '{items:[{note:$note,revision:1}],state:"later"}')" | jq -e '.ok'
call_tool archive_note "$(jq -cn --argjson note "$note" '{note:$note,revision:2,archived:true}')" | jq -e '.archived'
call_tool notes_board '{"archived":true}' | jq -e '.items[0].text=="Срок"'
call_tool archive_note "$(jq -cn --argjson note "$note" '{note:$note,revision:3,archived:false}')" | jq -e '.archived==false'
call_tool note_delete "$(jq -cn --argjson note "$note" '{note:$note,revision:4}')" | jq -e '.ok'
card='{"card":{"id":"123"}}'
call_tool research_enqueue '{"id":"123"}' | jq -e '.phase=="queued" and .created'
call_tool research_enqueue '{"id":"123"}' | jq -e '.phase=="queued" and .created==false'
# Fields edited through MCP must appear in the UI and survive a restart.
call_tool board_field_layout_save '{"board":"research","layout":{"revision":0,"hidden":[],"fields":[{"id":"reply","title":"Ответ поставщика","kind":"date","visible":false}]}}' | jq -e '.revision==1'
call_tool board_field_values_save '{"board":"research","record":"123","entry":{"revision":0,"values":{"reply":"2027-02-01"}}}' | jq -e '.revision==1'
# A planned purchase keeps the journal without reappearing on the research board.
call_tool kanzo_boards "$card" | jq -e '.boards|any(.project=="pens" and .linked==false) and any(.kind=="research" and .linked==false) and any(.kind=="primary" and .linked)'
for _ in 1 2; do
  call_tool project_link '{"id":"123","project":"pens"}' | jq -e '.included'
done
task=$(call_tool kanzo_boards "$card" | jq -er '.boards[]|select(.project=="pens" and .linked)|.task')
must_fail call_tool kanzo_task_delete "$(jq -cn --argjson task "$task" '{task:$task}')"
must_fail call_tool kanzo_update "$(jq -cn --argjson task "$task" '{task:$task,project:"pens"}')"
call_tool purchase_groups '{"id":"123"}' | jq -e '.items[0].links|length==2'
call_tool research_board | jq -e '.items[0].id=="123" and (.items[0]|has("profile")|not)'
call_tool purchase_board_remove "$(jq -cn --argjson task "$task" '{task:$task,project:"pens"}')" | jq -e '.included==false'
call_tool kanzo_boards "$card" | jq -e '.boards|any(.project=="pens" and .excluded)'
must_fail call_tool archive_task "$(jq -cn --argjson task "$task" '{task:$task,project:"pens",archived:true,title:"Ручки"}')"
call_tool project_link '{"id":"123","project":"pens"}' | jq -e '.included'
must_fail call_tool archive_task "$(jq -cn --argjson task "$task" '{task:$task,project:"pens",archived:true,title:"Старый заголовок"}')"
call_tool archive_task "$(jq -cn --argjson task "$task" '{task:$task,project:"pens",archived:true,title:"Ручки"}')" | jq -e '.archived'
call_tool kanzo_board '{"project":"pens"}' | jq -e '.tasks==[]'
call_tool archive_task "$(jq -cn --argjson task "$task" '{task:$task,project:"pens",archived:false}')" | jq -e '.archived==false'
for project in pens zakupki; do
  call_tool kanzo_board "$(jq -cn --arg project "$project" '{project:$project}')" | jq -e --argjson task "$task" '[.tasks[].id]==[$task]'
done
call_tool kanzo_board | jq -e --argjson task "$task" '[.tasks[].id]==[$task]'
if [[ ${ZAKAZ_CHECK_REGISTRY:-0} == 1 ]]; then
  registry_tool search '{"filters":{"inn":"7802942961"}}' | jq -e '{rows:(.rows|length), fetched:.fetched_utc}'
fi
call_tool role_save '{"name":"Снабжение","prompt":"Проверь сроки","revision":0}' | jq -e '.revision==1'
call_tool agent_save '{"name":"Снабжение","prompt":"Проверь цены","model":"test","options":{"speed":"priority","effort":"low"},"revision":0}' | jq -e '.revision==1'
call_tool agent_main '{"name":"Снабжение","revision":1}' | jq -e '.name=="Снабжение"'
# Simulate the desktop bridge recording a task-bound chat in the disposable home.
# This checks journal/board synchronization without sending a turn to Codex.
test_chat(){
  printf 'Authorization: Bearer %s\n' "$(cat "$db/access")" | curl -fsS -H @- \
    -H 'Content-Type: application/json' -d "$1" http://127.0.0.1:18781/v1/chat
}
test_chat "$(jq -cn --argjson task "$task" '{action:"start",task:$task,thread:"bad-run",agent:"Снабжение",model:"test",revision:1,message:"Проверить"}')" >/dev/null
test_chat '{"action":"finish","phase":"error","thread":"bad-run"}' >/dev/null
workspace research_started '{"id":"123","thread":"bad-run"}' | jq -e '.phase=="queued" and .revision==1 and .kanzo_warning!=null'
test_chat "$(jq -cn --argjson task "$task" '{action:"start",task:$task,thread:"smoke",writer:"0123456789abcdef0123456789abcdef",agent:"Снабжение",model:"test",revision:1,message:"Проверить"}')" | jq -e '.thread=="smoke"'
for _ in 1 2; do
  workspace research_started '{"id":"123","thread":"smoke"}' | jq -e '.phase=="specs" and .revision==2 and .kanzo_warning==null'
done
call_tool kanzo_task "$(jq -cn --argjson task "$task" '{task:$task}')" | jq -e '.task.status=="doing"'
call_tool card_history '{"id":"123"}' | jq '.items[0] | del(.recorded_at) | .decision="Проверено"' |
  ZAKAZ_SPB_WRITER=0123456789abcdef0123456789abcdef call_tool card_save - | jq -e '.revision==3'
test_chat '{"action":"finish","phase":"ready","thread":"smoke"}' >/dev/null
test_chat '{"action":"start","thread":"chat-one","agent":"Снабжение","model":"test","revision":1,"message":"Первый"}' >/dev/null
test_chat '{"action":"finish","phase":"ready","thread":"chat-one"}' >/dev/null
test_chat '{"action":"archive","thread":"chat-one"}' >/dev/null
test_chat '{"action":"start","thread":"chat-two","previous":"chat-one","agent":"Снабжение","model":"test","revision":1,"message":"Второй"}' >/dev/null
test_chat '{"action":"finish","phase":"ready","thread":"chat-two"}' >/dev/null
for op in chat schedule visit_summary visit_read; do
  [[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/workspace/$op" -H "Origin: $url" -H 'Content-Type: application/json' -d '{}') == 404 ]]
done
call_tool view_save '{"name":"В работе","query":"status:doing","revision":0}' | jq -e '.revision==1'
stop_app
: > "$testhome/state"
start_app
test_chat '{"action":"get","thread":"chat-two"}' | jq -e '.previous=="chat-one" and ([.messages[].text]==["Первый","Второй"])'
test_chat '{"action":"list","archived":true}' | jq -e '.items[0].successor=="chat-two"'
curl -fsS "$url/contracts/file/$document" | cmp "$testhome/attachment" -
call_tool roles | jq -e '.items[0].prompt=="Проверь сроки"'
call_tool board_field_values '{"board":"research","records":["123"]}' | jq -e '.fields[0].visible==false and .entries["123"].values.reply=="2027-02-01"'
call_tool agent_get '{"name":"Снабжение","revision":1}' | jq -e '.options=={"speed":"priority","effort":"low"} and .prompt=="Проверь цены"'
call_tool agents | jq -e '[.items[]|select(.main)|.name]==["Снабжение"]'
call_tool views | jq -e '.items[0].query=="status:doing"'
call_tool card_history '{"id":"123"}' | jq -e '.changes[0].actor=={"kind":"agent","name":"Снабжение"}'
call_tool research_get '{"id":"123"}' | jq -e '.history[0].actor.kind=="system" and .stage_change.revision==2 and .stage_change.actor.kind=="ui"'
# Seed a disposable public feed without network access. Only this test home owns these rows.
printf 'Authorization: Bearer %s\n' "$(cat "$db/access")" | curl -fsS -H @- \
  -H 'Content-Type: application/json' -d '{"total":1,"rows":[{"id":"987","number":"Т-987","title":"Тест","detail_url":"http://estore.gz-spb.ru/electronicshop/procedure/form/view/987/"}]}' \
  http://127.0.0.1:18781/v1/feed_replace >/dev/null
registry_tool feed_read | jq -e '.data.rows[0].id=="987"'
call_tool feed_exclude '{"id":"987","excluded":true}' | jq -e '.excluded'
registry_tool feed_read | jq -e '.data.rows==[] and .excluded[0].id=="987"'
call_tool feed_exclude '{"id":"987","excluded":false}' | jq -e '.excluded==false'
call_tool feed_save '{"id":"987"}' | jq -e '.id=="987" and .task>0'
call_tool research_enqueue '{"id":"987","from_feed":true}' | jq -e '.created'
call_tool research_link '{"id":"987","related":"123","linked":true}' | jq -e '.linked'
call_tool research_link '{"id":"987","related":"123","linked":false}' | jq -e '.linked==false'
must_fail call_tool tender_decide '{"id":"987","revision":1,"action":"approved"}'
call_tool tender_decide '{"id":"987","revision":1,"action":"archived"}' | jq -e '.archived and .history[0].actor.kind=="mcp"'
call_tool tender_decide '{"id":"987","revision":2,"action":"restore"}' | jq -e '.archived==false'
feed_task=$(call_tool research_get '{"id":"987"}' | jq -er '.links[]|select(.project=="zakupki")|.task')
reply=$(call_tool kanzo_update "$(jq -cn --argjson task "$feed_task" '{task:$task,comment:"Проверить сроки"}')" |
  jq -ec '.comments[0]|{id:"987",task:.task_id,comment:.id,text:.body}')
must_fail call_tool research_reply "$(jq -c '.text="Другой текст"' <<< "$reply")"
call_tool research_reply "$reply" | jq -e '.revision==4 and .kanzo_warning==null'
call_tool research_reply "$reply" | jq -e '.duplicate'
# Test the agent tools against a disposable store, without contacting a model.
item=$(call_tool tender_item '{"id":"123","line":"ink","title":"Чернила","unit":"шт","quantity":"2","unit_kopecks":100,"parameters":[{"name":"Объём","value":"70 мл"}],"spec_url":"https://example.org/spec","supplier":"Клякса","url":"https://example.org/ink","revision":0}')
jq -e '.plan.parameters[0].value=="70 мл" and .plan.spec_url=="https://example.org/spec" and .url=="https://example.org/ink" and .price_kopecks==200 and .task>0 and .kanzo_warning==null' <<< "$item"
call_tool workspace_search '{"kind":"purchases","on_purchases_board":true,"query":"клякса объём 70 мл"}' | jq -e '.purchases.items|any(.title=="Чернила" and .plan.supplier=="Клякса")'
must_fail call_tool order_status "$(jq -c '{id:"123",related:.id,revision,status:"ordered"}' <<< "$item")"
test_chat "$(jq -cn --argjson task "$task" '{action:"start",task:$task,thread:"advice",writer:"fedcba9876543210fedcba9876543210",agent:"Снабжение",model:"test",revision:1,message:"Стоит ли участвовать?"}')" >/dev/null
(
  export ZAKAZ_SPB_WRITER=fedcba9876543210fedcba9876543210
  call_tool research_update '{"id":"123","revision":3,"phase":"not_recommended","note":"Не участвовать. Поставка позже срока.","risks":"Просрочка","next_action":"Пересмотреть при переносе срока поставки"}' | jq -e '.revision==4 and .kanzo_warning==null'
  must_fail call_tool research_decline '{"id":"123","revision":4,"reason":"Просрочка"}'
  must_fail call_tool tender_decide '{"id":"123","revision":4,"action":"archived"}'
  must_fail call_tool personal_task '{"id":"123","key":"close","text":"Оформить отказ и архивировать исследование","blocking":true}'
)
test_chat '{"action":"finish","phase":"ready","thread":"advice"}' >/dev/null
call_tool research_get '{"id":"123"}' | jq -e '.phase=="not_recommended" and .history[0].actor.kind=="agent" and .revision==4 and .archived==false and .waiting==false and .personal_tasks==[] and .related_purchases[0].plan.status=="planned" and .placements[0].status=="review"'
call_tool research_board | jq -e '.items|any(.id=="123" and .purchase_stage=="planned" and .open_tasks==0 and .phase=="not_recommended")'
call_tool research_update '{"id":"123","revision":4,"phase":"checking","note":"Заказчик изменил срок","next_action":"Уточнить цвет"}' | jq -e '.revision==5'
call_tool personal_task '{"id":"123","key":"colour","text":"Уточнить цвет","reason":"В спецификации два варианта","blocking":true}' | jq -e '.note>0'
call_tool research_get '{"id":"123"}' | jq -e '.waiting and .events[0].kind=="question" and (.events|any(.kind=="chat_ready")) and .personal_tasks[0].text=="Уточнить цвет" and .personal_tasks[0].reason=="В спецификации два варианта" and .related_purchases[0].price_kopecks==200 and .placements[0].status=="doing"'
call_tool workspace_search '{"kind":"purchases","on_purchases_board":true,"query":"Ручки"}' | jq -e '.purchases.items|any(.title=="Чернила")'
call_tool archive_list '{}' | jq -e '.items==[]'
call_tool tender_decide '{"id":"123","revision":5,"action":"archived"}' | jq -e '.archived'
call_tool archive_list '{}' | jq -e '.items|length==2'
call_tool kanzo_board '{"project":"pens"}' | jq -e '.tasks==[]'
call_tool kanzo_board '{"project":"zakupki"}' | jq -e '.tasks==[]'
call_tool kanzo_project_delete '{"project":"pens"}' | jq -e '.slug=="pens"'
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
