# One-minute GNOME Wayland check

Build first: `CARGO_TARGET_DIR="$PWD/target/native-risk" cargo build --manifest-path spikes/native-risk/Cargo.toml`.
Trevor runs `spikes/native-risk/manual.sh` on his own desktop. It uses a fresh temporary app profile and does not connect to a server. Close the window when finished.

1. Drag the title area; double-click it to maximise and restore.
2. Resize from each of the four edges and four corners. Check cursor and window follow the pointer; right-click the title and check the window menu.
3. Try minimise, maximise and close. Relaunch with `PP_TILING_WM=1 spikes/native-risk/manual.sh`; confirm the title buttons disappear.
4. Focus the text field, use an installed IBus input method, compose and commit text; check candidate placement and that Enter commits the candidate. The private IBus engine passed, but its connection to this Slint field still needs this check.
5. Record GNOME version, scaling, input method, pass/fail and any symptoms. The harness is an experiment; a pass here does not establish presentation rate, CPU, or AT-SPI behavior.
