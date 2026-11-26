# Wayland refocus

`just native-interactions --phase refocus --replay interaction-pp-headless-svZHq8` ran on private Mutter 51.1 with the local Navidrome fixture. The normal window was 1280×800, the maximised window 1744×921 and the edge-resized window 1120×800.

```text
PASS normal pointer enter: Artists, Wayland (116.0, 218.0), Slint (116.0, 218.0)
PASS maximised Alt+Tab stationary: Albums, Wayland (116.0, 182.0), Slint (116.0, 182.0)
PASS resized Alt+Tab then motion: Artists, Wayland (116.0, 218.0), Slint (116.0, 218.0)
PASS resized paused Alt+Tab stationary: Albums, Wayland (116.0, 182.0), Slint (116.0, 182.0)
```

The stationary case placed the pointer over Artists before switching away and moved it to Albums while the second client covered Patina. On return, `wl_pointer.enter` supplied `(116, 182)`. The first press used that position and opened Albums without a `wl_pointer.motion` event. Window geometry stayed stable during each focus handoff.

The packaged binary also passed all nine playing cases. With the proof's existing log filter, `PATINA_DEBUG_INPUT=1` emitted `event="trace-start"` and press events on a fresh launch. A separate private session applied 125% and 150% output scaling while the second client covered Patina. The scale changes reached Slint, and stationary first clicks on Albums and Artists passed at both scales.

The reported offset did not reproduce in these sessions. The new trace records pointer entry and exit, the first position and its scale, keyboard focus, and changes in size and scale.

Captures after the first click during playback are available for the [normal](normal.png), [maximised](maximised.png) and [resized](resized.png) windows.
