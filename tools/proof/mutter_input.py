"""Virtual pointer for the private headless Mutter session (org.gnome.Mutter.RemoteDesktop).

Real compositor input: Mutter delivers these as pointer events with serials, which is what
xdg_toplevel move/resize need. Only ever talks to the session bus it is started on; headless.sh makes
that the private one. Runs under the system python (needs gi). Commands on stdin, one per line:
  move DX DY | down [BUTTON] | up [BUTTON] | wheel STEPS | shift | key EVDEV_CODE | quit
"ok" is printed after each command. The default button is BTN_LEFT (272).
"shift" taps Left Shift: the first key event makes Mutter add a keyboard to the seat, without which
no window in a headless session ever receives keyboard focus.
"""
import sys, gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib
import os
assert os.environ.get("PP_HEADLESS") == "1", "refusing to inject input outside the private headless session"
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
NAME, IFACE = "org.gnome.Mutter.RemoteDesktop", "org.gnome.Mutter.RemoteDesktop.Session"
(path,) = bus.call_sync(NAME, "/org/gnome/Mutter/RemoteDesktop", NAME, "CreateSession", None, None, 0, 5000, None).unpack()
call = lambda method, args=None: bus.call_sync(NAME, path, IFACE, method, args, None, 0, 5000, None)
call("Start")
print("ok", flush=True)
for line in sys.stdin:
    parts = line.split()
    if not parts or parts[0] == "quit":
        break
    if parts[0] == "move":
        call("NotifyPointerMotionRelative", GLib.Variant("(dd)", (float(parts[1]), float(parts[2]))))
    elif parts[0] in ("down", "up"):
        button = int(parts[1]) if len(parts) > 1 else 272
        call("NotifyPointerButton", GLib.Variant("(ib)", (button, parts[0] == "down")))
    elif parts[0] == "wheel":
        call("NotifyPointerAxisDiscrete", GLib.Variant("(ui)", (0, int(parts[1]))))
    elif parts[0] == "key":  # evdev keycode, tap
        for state in (True, False):
            call("NotifyKeyboardKeycode", GLib.Variant("(ub)", (int(parts[1]), state)))
    elif parts[0] == "shift":
        for state in (True, False):
            call("NotifyKeyboardKeycode", GLib.Variant("(ub)", (42, state)))  # KEY_LEFTSHIFT
    print("ok", flush=True)
call("Stop")
