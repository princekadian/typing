#!/usr/bin/env bash
# Runs the real application on a virtual display and photographs every page.
set -eu
sudo apt-get install -y -qq xdotool imagemagick openbox > /dev/null
cargo build --bin keywright --example demo_data
data=$(mktemp -d)
./target/debug/examples/demo_data "$data" 150
Xvfb :9 -screen 0 1280x860x24 > /dev/null 2>&1 &
export DISPLAY=:9 KEYWRIGHT_DATA=$data LIBGL_ALWAYS_SOFTWARE=1 KEYWRIGHT_LOG=info
sleep 1; openbox > /dev/null 2>&1 & sleep 1
# The desktop has no theme setting here, so both themes are fixed.
theme() { printf '[appearance]\ntheme_mode = "Fixed"\ntheme = "%s"\n' "$1" > "$data/settings-1.toml"; }
start() { ./target/debug/keywright & app=$!; sleep 4; xdotool search --name Keywright windowactivate --sync; }
stop() { xdotool key alt+F4; wait $app || true; }
shot() { sleep 0.7; import -window root "out/$1.png"; echo "$1"; }
page() { xdotool mousemove "$((X + 60))" "$((Y + 76 + $1 * 35))" click 1; }
locate() { eval "$(xdotool getwindowgeometry --shell "$(xdotool search --name Keywright | tail -1)")"; Y=$((Y - 20)); echo "window at $X,$Y"; }  # xdotool counts the title bar twice

theme Graphite; start; locate
shot dashboard
n=0; for name in dashboard practice tests adaptive analytics progress history achievements settings; do
  page $n; shot "page-$name"; n=$((n + 1))
done
click() { xdotool mousemove "$((X + $1))" "$((Y + $2))"; sleep 0.3; xdotool click 1; sleep 0.3; }
page 4; sleep 0.5; click 857 220; sleep 0.5; shot key-details
page 8; sleep 0.5; click 612 82; shot settings-keyboard
click 938 82; shot settings-data
page 2; sleep 0.5; click 560 190; shot tests-words; click 270 392; sleep 1
xdotool type --delay 130 "abcd the quic and fore this hers some what ever it "; sleep 1; shot results
xdotool mousemove "$((X + 500))" "$((Y + 300))" click --repeat 8 5; shot results-2
click 70 76; click 458 138; sleep 1
xdotool type --delay 60 "the xuick and"; shot typing
xdotool key Escape; sleep 0.5; stop
theme Paper; start; locate
shot light-dashboard; page 4; shot light-analytics
xdotool mousemove "$((X + 500))" "$((Y + 600))"; sleep 0.2
xdotool mousemove "$((X + 500))" "$((Y + 300))" click --repeat 12 5; shot light-analytics-2
stop
cat "$data/keywright.log"
