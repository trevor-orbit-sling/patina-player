#!/usr/bin/env bash
# Run inside a desktop session with playerctl installed; pass a fake-player binary as $1.
set -euo pipefail
binary=${1:-target/debug/examples/fake-player}
log=$(mktemp)
monitor=$(mktemp)
pid= monitor_pid=
cleanup() { [[ -z $pid ]] || kill "$pid" 2>/dev/null || true; [[ -z $monitor_pid ]] || kill "$monitor_pid" 2>/dev/null || true; rm -f "$log" "$monitor"; }
trap cleanup EXIT
dbus-monitor "interface='org.freedesktop.Notifications',member='Notify'" >"$monitor" 2>&1 & monitor_pid=$!
"$binary" >"$log" 2>&1 & pid=$!
for _ in {1..100}; do grep -q '^Ready' "$log" && break; kill -0 "$pid"; sleep .05; done
grep '^Portal settings:' "$log"
playerctl --player=PatinaPlayer status | grep '^Playing$'
playerctl --player=PatinaPlayer metadata title | grep '^First track$'
playerctl --player=PatinaPlayer metadata mpris:artUrl | grep '^file://'
playerctl --player=PatinaPlayer next
for _ in {1..100}; do [[ $(playerctl --player=PatinaPlayer metadata title) == 'Next track' ]] && break; sleep .05; done
playerctl --player=PatinaPlayer metadata title | grep '^Next track$'
playerctl --player=PatinaPlayer play-pause
for _ in {1..100}; do [[ $(playerctl --player=PatinaPlayer status) == Paused ]] && break; sleep .05; done
playerctl --player=PatinaPlayer status | grep '^Paused$'
"$binary" --previous
for _ in {1..100}; do [[ $(playerctl --player=PatinaPlayer metadata title) == 'First track' ]] && break; sleep .05; done
playerctl --player=PatinaPlayer metadata title | grep '^First track$'
"$binary" --play-pause
for _ in {1..100}; do [[ $(playerctl --player=PatinaPlayer status) == Playing ]] && break; sleep .05; done
playerctl --player=PatinaPlayer status | grep '^Playing$'
"$binary" --show
for _ in {1..100}; do grep -q 'Command: Show' "$log" && break; sleep .05; done
grep 'Command: Show' "$log"
grep 'Track notification sent: false' "$log"
sleep 1.1
"$binary" --next
for _ in {1..100}; do grep -q 'Track notification sent: true' "$log" && break; sleep .05; done
grep 'Track notification sent: true' "$log"
for _ in {1..100}; do grep -q 'member=Notify' "$monitor" && break; sleep .05; done
grep -A 8 'member=Notify' "$monitor"
