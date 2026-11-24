"""A virtual mouse for the private headless Mutter session (org.gnome.Mutter.RemoteDesktop): real
compositor input, with every button. Like mutter_input.py, it only ever talks to the session bus it
is started on, and refuses to run outside headless.sh. Runs under the system python (needs gi).

Commands on stdin, one per line ("ok" is printed after each):
  move DX DY | button EVDEV_CODE 1|0 | scroll DY | quit        (272 left, 273 right)
"""
import os, sys, gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib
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
    elif parts[0] == "button":
        call("NotifyPointerButton", GLib.Variant("(ib)", (int(parts[1]), parts[2] == "1")))
    elif parts[0] == "scroll":
        call("NotifyPointerAxisDiscrete", GLib.Variant("(ui)", (0, int(parts[1]))))
    print("ok", flush=True)
call("Stop")
