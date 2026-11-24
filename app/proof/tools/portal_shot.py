"""Full-screen capture through the desktop screenshot portal (works on GNOME Wayland). Needs the system python for gi.

Usage: /usr/bin/python3 portal_shot.py OUT.png [timeout-seconds]
"""
import sys, gi, shutil, urllib.parse
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib
out = sys.argv[1]
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
sender = bus.get_unique_name()[1:].replace('.', '_')
token = 'ppshot%d' % GLib.random_int_range(1, 1 << 30)
path = f'/org/freedesktop/portal/desktop/request/{sender}/{token}'
loop = GLib.MainLoop()
res = {}
def on_resp(conn, snd, opath, iface, sig, params):
    code, results = params.unpack()
    res['code'] = code; res['uri'] = results.get('uri'); loop.quit()
bus.signal_subscribe('org.freedesktop.portal.Desktop', 'org.freedesktop.portal.Request', 'Response', path, None, 0, on_resp)
bus.call_sync('org.freedesktop.portal.Desktop', '/org/freedesktop/portal/desktop', 'org.freedesktop.portal.Screenshot', 'Screenshot',
    GLib.Variant('(sa{sv})', ('', {'handle_token': GLib.Variant('s', token), 'interactive': GLib.Variant('b', False), 'modal': GLib.Variant('b', False)})), None, 0, 5000, None)
GLib.timeout_add_seconds(int(sys.argv[2]) if len(sys.argv) > 2 else 8, loop.quit)
loop.run()
if res.get('uri'):
    src = urllib.parse.unquote(res['uri'][7:]); shutil.move(src, out); print('ok', out)
else:
    print('fail', res); sys.exit(1)
