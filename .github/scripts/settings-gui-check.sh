#!/usr/bin/env bash
# Synthetic profile; exercises actual Linux GUI controls, never real credentials.
set -Eeuo pipefail
trap 'code=$?; echo "::error::Settings GUI check failed at line $LINENO (exit $code)"; grep "GUI_TEST:" audit-output/settings-gui.log | sed "s/^/::warning::/" || true; for file in audit-output/settings-*.txt; do [ -f "$file" ] || continue; echo "::notice::OCR output from $file"; head -40 "$file" | sed "s/^/::notice::/"; done' ERR
export ARCHX_CONFIG_DIR="$PWD/audit-output/settings-profile"
rm -rf "$ARCHX_CONFIG_DIR"
mkdir -p "$ARCHX_CONFIG_DIR"
cat > "$ARCHX_CONFIG_DIR/free-tier-list.md" <<'DATA'
### [AlphaTest](https://example.invalid)
Synthetic provider alpha.
| Model | Context |
| shared-model | 128K |
### [BetaTest](https://example.invalid)
Synthetic provider beta.
| Model | Context |
| shared-model | 32K |
DATA
./target/debug/archx-ai-lab > audit-output/settings-gui.log 2>&1 & pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
wid=$(xdotool search --sync --onlyvisible --name '^Archx AI Lab$' | head -1)
xdotool windowsize "$wid" 1280 800
xdotool windowfocus --sync "$wid"
sleep 3
click() { xdotool mousemove --sync --window "$wid" "$1" "$2"; sleep 0.3; xdotool click 1; sleep 2; }
screen() { import -window "$wid" "audit-output/settings-$1.png"; tesseract "audit-output/settings-$1.png" stdout 2>/dev/null > "audit-output/settings-$1.txt"; cat "audit-output/settings-$1.txt"; }
click 90 250  # launcher -> Agent
click 90 118  # Agent -> Settings
screen providers
grep -qi 'Providers' audit-output/settings-providers.txt
click 320 197 # Free-tier models
screen free-list
grep -qi 'AlphaTest' audit-output/settings-free-list.txt
grep -qi 'BetaTest' audit-output/settings-free-list.txt
# Find the search control from OCR rather than guessing the panel height.
coords=$(tesseract audit-output/settings-free-list.png stdout tsv 2>/dev/null | awk -F '\t' 'tolower($12)=="search" && $7>460 { print $7+20, $8+10; exit }')
test -n "$coords"
read -r x y <<< "$coords"
click "$x" "$y"
xdotool type --window "$wid" --clearmodifiers --delay 20 'shared-model'
sleep 2
screen free-search
grep -qi 'shared-model' audit-output/settings-free-search.txt
grep -qi 'AlphaTest' audit-output/settings-free-search.txt
grep -qi 'BetaTest' audit-output/settings-free-search.txt
coords=$(tesseract audit-output/settings-free-search.png stdout tsv 2>/dev/null | awk -F '\t' 'tolower($12)=="alphatest" && $7>460 { printf "%d %d\n", $7+200, $8+($10/2); exit }')
test -n "$coords"
read -r x y <<< "$coords"
echo "::notice::Clicking provider card at $x,$y"
click "$x" "$y"
screen free-detail
grep -qi 'shared-model' audit-output/settings-free-detail.txt
grep -qi 'Synthetic provider alpha' audit-output/settings-free-detail.txt
coords=$(tesseract audit-output/settings-free-detail.png stdout tsv 2>/dev/null | awk -F '\t' 'tolower($12)=="close" && $7>600 { printf "%d %d\n", $7+($9/2), $8+($10/2); exit }')
test -n "$coords"
read -r x y <<< "$coords"
click "$x" "$y"
screen free-closed
! grep -qi 'Synthetic provider alpha' audit-output/settings-free-closed.txt
grep -qi 'AlphaTest' audit-output/settings-free-closed.txt
# General -> Personalisation: enter synthetic names and verify persisted values.
click 320 235
screen general
coords=$(tesseract audit-output/settings-general.png stdout tsv 2>/dev/null | awk -F '\t' 'tolower($12)=="personalisation" && $7>270 && $7<460 { printf "%d %d\n", $7+20, $8+($10/2); exit }')
test -n "$coords"
read -r x y <<< "$coords"
click "$x" "$y"
screen names
coords=$(tesseract audit-output/settings-names.png stdout tsv 2>/dev/null | awk -F '\t' 'tolower($12)=="your" && $7>460 { x=$7; y=$8; line=$2 FS $3 FS $4 FS $5; next } tolower($12)=="name" && x && line==$2 FS $3 FS $4 FS $5 { printf "%d %d\n", x+25, y+($10/2); exit }')
test -n "$coords"
read -r x y <<< "$coords"
click "$x" "$y"
xdotool type --window "$wid" --clearmodifiers --delay 20 'SyntheticUser'
sleep 2
screen name-typed
grep -qi 'SyntheticUser' audit-output/settings-name-typed.txt
python3 - <<'PY'
import json, os, pathlib
files = list(pathlib.Path(os.environ['ARCHX_CONFIG_DIR']).rglob('*.json'))
assert any(json.loads(p.read_text()).get('body', {}).get('user_name') == 'SyntheticUser' for p in files), files
PY
# Restart, return through actual navigation and ensure the name survived.
kill "$pid"; wait "$pid" || true
./target/debug/archx-ai-lab > audit-output/settings-gui-restart.log 2>&1 & pid=$!
wid=$(xdotool search --sync --onlyvisible --name '^Archx AI Lab$' | head -1)
xdotool windowsize "$wid" 1280 800
xdotool windowfocus --sync "$wid"
sleep 3
click 90 250
click 90 118
click 320 235
screen general-restarted
coords=$(tesseract audit-output/settings-general-restarted.png stdout tsv 2>/dev/null | awk -F '\t' 'tolower($12)=="personalisation" && $7>270 && $7<460 { printf "%d %d\n", $7+20, $8+($10/2); exit }')
test -n "$coords"
read -r x y <<< "$coords"
click "$x" "$y"
screen names-restarted
grep -qi 'SyntheticUser' audit-output/settings-names-restarted.txt
