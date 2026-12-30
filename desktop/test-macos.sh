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
call_tool(){ HOME="$testhome" "$bin/zakupki-mcp" call "$@"; }
start_app
curl -fsS "$url/" | grep -q /workspace/ui.js
curl -fsS -X POST "$url/workspace/settings" -H "Origin: $url" -H 'Content-Type: application/json' -d '{}' | jq -e '.roles==[] and .views==[]'
[[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/mcp") == 401 ]]
[[ $(curl -s -o /dev/null -w '%{http_code}' -X POST http://127.0.0.1:18781/v1/profiles) == 401 ]]
[[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/workspace/settings" -H 'Origin: https://example.org') == 403 ]]
call_tool profiles | jq -e '.items==[]'
if [[ -n ${ZAKAZ_TEST_BINARY:-} ]]; then
  HOME="$testhome" ZAKAZ_TEST_ADAPTER="$bin/zakupki-mcp" "$ZAKAZ_TEST_BINARY" --ignored isolated_registration
fi
call_tool kanzo_board | jq -e '.tasks==[]'
# Discover an empty board, link a single saved purchase twice and verify that
# the two views share the same task. This uses only the temporary test home.
curl -fsS "$url/api/projects" -H "Origin: $url" -H 'Content-Type: application/json' -d '{"slug":"pens","name":"Ручки"}' >/dev/null
call_tool kanzo_boards | jq -e '.boards|any(.project=="pens" and .tool=="project_link")'
call_tool profile_save '{"profile":"test","name":"Тест","revision":0,"selection":{"terms":["ручки"]}}' | jq -e '.revision==1'
call_tool profile_get '{"profile":"test"}' | jq -e '.profile=="test"'
call_tool card_save '{"profile":"test","id":"123","title":"Ручки","url":"https://example.org/123","revision":0,"stage":"inbox","decision":""}' | jq -e '.revision==1'
card='{"card":{"profile":"test","id":"123"}}'
call_tool research_enqueue '{"profile":"test","id":"123"}' | jq -e '.phase=="queued"'
call_tool kanzo_boards "$card" | jq -e '.boards|any(.project=="pens" and .linked==false) and any(.kind=="research" and .linked)'
for attempt in 1 2; do
  call_tool project_link '{"profile":"test","id":"123","project":"pens"}' | jq -e '.included'
done
call_tool kanzo_boards "$card" | jq -e '[.boards[]|select(.linked and .task)|.task]|length==2 and .[0]==.[1]'
call_tool kanzo_board '{"project":"pens"}' | jq -e '.tasks|length==1'
call_tool kanzo_board | jq -e '.tasks|length==1'
if [[ ${ZAKAZ_CHECK_REGISTRY:-0} == 1 ]]; then
  HOME="$testhome" "$bin/zakupki-mcp" list | jq '.tools|length'
  call_tool search '{"filters":{"inn":"7802942961"}}' | jq -e '{rows:(.rows|length), fetched:.fetched_utc}'
fi
call_tool role_save '{"name":"Снабжение","prompt":"Проверь сроки","revision":0}' | jq -e '.revision==1'
call_tool agent_save '{"name":"Снабжение","role":"Снабжение","prompt":"Проверь цены","skills":[],"knowledge":"Склад","model":"test","options":{"speed":"priority","effort":"low","web":false},"revision":0}' | jq -e '.revision==1'
for op in chat schedule; do
  [[ $(curl -s -o /dev/null -w '%{http_code}' -X POST "$url/workspace/$op" -H "Origin: $url" -H 'Content-Type: application/json' -d '{}') == 404 ]]
done
call_tool view_save '{"name":"В работе","query":"status:doing","revision":0}' | jq -e '.revision==1'
stop_app
: > "$testhome/state"
start_app
call_tool roles | jq -e '.items[0].prompt=="Проверь сроки"'
call_tool agent_get '{"name":"Снабжение","revision":1}' | jq -e '.options.speed=="priority" and .options.subagents and .options.web==false and .knowledge=="Склад"'
call_tool views | jq -e '.items[0].query=="status:doing"'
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
{"keys":["schedules","chats","agents","roles","files","work","projects","views","research","documents","cards","prices","feedback","profiles","registry","rules"],"stamp":2}
JSON
[[ -s "$db/backup-2/zakupki.sqlite3" && -d "$db/backup-2/kanzo" ]]
: > "$testhome/state"
start_app
call_tool roles | jq -e '.items==[]'
call_tool views | jq -e '.items==[]'
call_tool kanzo_board | jq -e '.tasks==[]'
stop_app
echo "OK: app lifecycle, authorization, database persistence, cleanup, Kanzo and MCP"
