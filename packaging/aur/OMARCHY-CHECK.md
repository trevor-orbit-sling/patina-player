# Omarchy check (about two minutes)

1. Install the package on an Omarchy machine and launch Patina Player. Confirm the header has no minimise, maximise or close buttons.
2. Run `hyprctl clients` and find Patina Player. Check its class is `io.github.trevororbitsling.PatinaPlayer`; apply a matching window rule and confirm it matches.
3. Use Hyprland shortcuts to tile, float and fullscreen the window, then restore it.
4. Start playback from a configured test server. Run `playerctl -p patina-player play-pause`, then `playerctl -p patina-player next`; check playback responds.
5. Select the Omarchy colour source once the settings control is available. Switch between a light and a dark Omarchy theme and check the app follows without restarting.
