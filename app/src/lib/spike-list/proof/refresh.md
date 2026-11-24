# WebKitGTK refresh investigation

WebKitGTK 2.54.2 can deliver 180 rAF callbacks/s here. The shipping Tauri dependency combination delivered 60 callbacks/s. This investigation ran on November 24 from 11:50 to 11:58 local time. All tests used the same local five-second stationary loop with an initial 1.2-second warmup. The Wayland desktop remained at 3440 × 1440, 180 Hz.

| Host and change | rAF Hz | WebKit vblank |
|---|---:|---|
| Tauri defaults | 60.00 | DRM 180 Hz |
| Explicit Always and accelerated 2D canvas | 59.99 | DRM 180 Hz |
| WEBKIT_DISPLAY_REFRESH_THROTTLE_FPS=180 | 60.00 | DRM 180 Hz |
| WEBKIT_DISPLAY_REFRESH_THROTTLE_FPS=30 | 30.00 | DRM 180 Hz |
| WEBKIT_DISABLE_DMABUF_RENDERER=1 | 60.00 | DRM 180 Hz |
| WEBKIT_DISABLE_COMPOSITING_MODE=1 | 60.00 | DRM 180 Hz |
| WEBKIT_FORCE_VBLANK_TIMER=1 and requested throttle 180 | 62.23 | Timer 60 Hz |
| WebKitGTK 4.1 MiniBrowser defaults | 60.00 | Same desktop |
| Same MiniBrowser with --features=!PreferPageRenderingUpdatesNear60FPS | 180.00 | Same desktop |

The safe Rust probe used Tauri’s `with_webview` in a disposable copy of the shell with a direct dependency on its existing `webkit2gtk = 2.0.2`. It read the actual settings and then navigated the same view to `webkit://gpu/stdout` after measuring. The native defaults were hardware policy Always and accelerated 2D canvas enabled. The deprecated accelerated-2d-canvas property read false. The default renderer reported AMD Radeon RX 7600 XT, DMA-BUF and GPU threaded rendering. The 30 Hz and forced-timer cases were visible with focus false. The default, explicit acceleration, 180 throttle and both MiniBrowser controls were visible and focused. [Raw controls and settings](refresh-probes.json) · [Rust probe source](refresh-probe.rs.txt)

On the GTK port, WebKit matches the GDK monitor to a DRM connector/CRTC, reads GDK’s millihertz value, and waits for DRM vertical blanks. Failure to obtain that monitor, a missing display ID, or an explicit timer override selects a software timer with a nominal 60 Hz rate. This machine reported the DRM path in the Tauri window. The timer control’s 180 request was rejected because 180 is not a divisor of 60. The fallback sleeps for an integer 16 ms per cycle, which explains its measured rate near 62. [GTK DRM monitor](https://github.com/WebKit/WebKit/blob/webkitgtk-2.54.2/Source/WebKit/UIProcess/glib/DisplayVBlankMonitorDRM.cpp) · [Monitor selection](https://github.com/WebKit/WebKit/blob/webkitgtk-2.54.2/Source/WebKit/UIProcess/glib/DisplayVBlankMonitor.cpp) · [Fallback timer](https://github.com/WebKit/WebKit/blob/webkitgtk-2.54.2/Source/WebKit/UIProcess/glib/DisplayVBlankMonitorTimer.cpp)

DisplayLink’s FPS environment variable only accepts nonzero divisors of the vblank rate. Independently, WebCore’s default page preference selects a display divisor near 60 Hz. For a 180 Hz output, that divisor is three. The public WebKit feature setter lets an embedder turn the preference off. MiniBrowser demonstrated the change on this display. The pinned Rust binding has no safe feature-list/setter API, so the application retains its stock setting. Enabling a safe binding for the public feature API would let Patina opt in and benchmark the library at 180 Hz. [DisplayLink throttle implementation](https://github.com/WebKit/WebKit/blob/webkitgtk-2.54.2/Source/WebKit/UIProcess/glib/DisplayLinkGLib.cpp) · [Default preference](https://github.com/WebKit/WebKit/blob/webkitgtk-2.54.2/Source/WTF/Scripts/Preferences/UnifiedWebPreferences.yaml#L6817) · [WebCore frame-rate selection](https://github.com/WebKit/WebKit/blob/webkitgtk-2.54.2/Source/WebCore/platform/graphics/AnimationFrameRate.cpp) · [WebKit feature API](https://webkitgtk.org/reference/webkit2gtk/stable/method.Settings.set_feature_enabled.html) · [2.54 release notes](https://webkitgtk.org/2026/09/16/webkitgtk-2.54-highlights.html)

To reproduce the feature comparison, serve a local page that counts successive rAF timestamps. Run each command in the GNOME Wayland session with that page URL.

```sh
GDK_BACKEND=wayland /usr/libexec/webkit2gtk-4.1/MiniBrowser "$page_url"
GDK_BACKEND=wayland /usr/libexec/webkit2gtk-4.1/MiniBrowser \
  --features='!PreferPageRenderingUpdatesNear60FPS' "$page_url"
```
