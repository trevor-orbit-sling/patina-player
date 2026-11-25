#!/usr/bin/env bash
set -euo pipefail
[[ ${PP_HEADLESS:-0} == 1 ]]
# The virtual monitor and serial are private to this fresh Mutter session.
sleep 1
call=(gdbus call --session --dest org.gnome.Mutter.DisplayConfig --object-path /org/gnome/Mutter/DisplayConfig)
for scale in 1.25 1.5; do
  state="$("${call[@]}" --method org.gnome.Mutter.DisplayConfig.GetCurrentState)"
  serial="$(sed -n 's/^(uint32 \([0-9]*\),.*/\1/p' <<< "$state")"
  echo "request scale=$scale serial=$serial"
  "${call[@]}" --method org.gnome.Mutter.DisplayConfig.ApplyMonitorsConfig "$serial" 1 "[(0, 0, $scale, 0, true, [('Meta-0', '1920x1200@180.000', @a{sv} {})])]" '{}'
  "${call[@]}" --method org.gnome.Mutter.DisplayConfig.GetCurrentState
  WAYLAND_DEBUG=1 timeout 3 target/native-risk/debug/patina-native-risk >"spikes/native-risk/proof/scale-${scale}.log" 2>&1 || test "$?" -eq 124
done
