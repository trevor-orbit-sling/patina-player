#!/usr/bin/python3
"""Fake only the Settings.Read call on the private proof bus."""
import os, gi
assert os.environ.get('PP_HEADLESS') == '1'
gi.require_version('Gio','2.0')
from gi.repository import Gio, GLib
bus=Gio.bus_get_sync(Gio.BusType.SESSION,None)
xml='''<node><interface name="org.freedesktop.portal.Settings"><method name="Read"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method></interface></node>'''
info=Gio.DBusNodeInfo.new_for_xml(xml)
def read(_bus,_sender,_path,_iface,_method,params,invocation):
    namespace,key=params.unpack()
    if (namespace,key)!=('org.gnome.desktop.wm.preferences','button-layout'):
        invocation.return_dbus_error('org.freedesktop.portal.Error.NotFound','Unknown setting')
        return
    invocation.return_value(GLib.Variant('(v)',(GLib.Variant('s',os.environ['PP_FAKE_LAYOUT']),)))
bus.register_object('/org/freedesktop/portal/desktop',info.interfaces[0],read,None,None)
bus.call_sync('org.freedesktop.DBus','/org/freedesktop/DBus','org.freedesktop.DBus','RequestName',GLib.Variant('(su)',('org.freedesktop.portal.Desktop',0)),None,0,5000,None)
print('portal ready',flush=True)
GLib.MainLoop().run()
