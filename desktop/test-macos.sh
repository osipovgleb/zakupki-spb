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
if [[ ${ZAKAZ_CHECK_REGISTRY:-0} == 1 ]]; then
  HOME="$testhome" "$bin/zakupki-mcp" list | jq '.tools|length'
  call_tool search '{"filters":{"inn":"7802942961"}}' | jq -e '{rows:(.rows|length), fetched:.fetched_utc}'
fi
call_tool role_save '{"name":"Снабжение","prompt":"Проверь сроки","revision":0}' | jq -e '.revision==1'
call_tool view_save '{"name":"В работе","query":"status:doing","revision":0}' | jq -e '.revision==1'
stop_app
: > "$testhome/state"
start_app
call_tool roles | jq -e '.items[0].prompt=="Проверь сроки"'
call_tool views | jq -e '.items[0].query=="status:doing"'
stop_app
echo "OK: app lifecycle, authorization, database persistence, Kanzo and MCP"
