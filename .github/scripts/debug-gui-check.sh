#!/usr/bin/env bash
# Real mouse interaction against an isolated profile, not snapshot mode.
set -euo pipefail
export ARCHX_CONFIG_DIR="$PWD/audit-output/gui-config"
rm -rf "$ARCHX_CONFIG_DIR"
mkdir -p "$ARCHX_CONFIG_DIR"
pid=''
trap 'if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; fi' EXIT
launch() {
  ./target/debug/archx-ai-lab > audit-output/gui.log 2>&1 & pid=$!
  wid=$(xdotool search --sync --onlyvisible --name '^Archx AI Lab$' | head -1)
  xdotool windowsize "$wid" 900 480
  sleep 3
  # Launcher rail, then the Agent's Request debug item.
  xdotool mousemove --window "$wid" 90 250 click 1
  sleep 3
  xdotool mousemove --window "$wid" 90 157 click 1
  sleep 3
}
read_screen() {
  import -window "$wid" "audit-output/$1.png"
  tesseract "audit-output/$1.png" stdout 2>/dev/null > "audit-output/$1.txt"
  cat "audit-output/$1.txt"
}
launch
read_screen first
grep -qi 'OK, got it' audit-output/first.txt
grep -qi 'Stage tells you' audit-output/first.txt
xdotool mousemove --window "$wid" 315 155 click 1
sleep 2
read_screen acknowledged
! grep -qi 'Stage tells you' audit-output/acknowledged.txt
python3 - <<'PY'
import json, os, pathlib
files = list(pathlib.Path(os.environ['ARCHX_CONFIG_DIR']).rglob('*.json'))
assert any('"debug_help_seen"' in p.read_text() and json.loads(p.read_text()).get('body', {}).get('debug_help_seen') is True for p in files), files
PY
kill "$pid"; wait "$pid" || true; pid=''
launch
read_screen restarted
! grep -qi 'Stage tells you' audit-output/restarted.txt
xdotool mousemove --window "$wid" 676 49 click 1
sleep 2
read_screen reopened
grep -qi 'Stage tells you' audit-output/reopened.txt
