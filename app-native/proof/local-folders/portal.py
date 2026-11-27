#!/usr/bin/python3
"""Stub only the FileChooser interface on the private headless session bus."""

import os
from pathlib import Path
import sys

from gi.repository import Gio, GLib

NAME = "org.freedesktop.portal.Desktop"
PATH = "/org/freedesktop/portal/desktop"
FILE_CHOOSER = "org.freedesktop.portal.FileChooser"
XML = f"""
<node><interface name="{FILE_CHOOSER}">
  <property name="version" type="u" access="read"/>
  <method name="OpenFile">
    <arg type="s" direction="in"/>
    <arg type="s" direction="in"/>
    <arg type="a{{sv}}" direction="in"/>
    <arg type="o" direction="out"/>
  </method>
</interface></node>
"""


def main():
    assert os.environ.get("PP_HEADLESS") == "1"
    assert Path(os.environ["XDG_RUNTIME_DIR"]).name.startswith("pp-headless-")
    folder = Path(sys.argv[1]).resolve()
    assert folder.parent.parent == Path("/tmp") and folder.parent.name.startswith("patina-local-")
    connection = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    iface = Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0]

    def open_file(bus, sender, _path, _interface, method, args, invocation):
        _parent, title, options = args.unpack()
        assert method == "OpenFile" and title == "Choose a music folder"
        assert options["directory"] is True and options["multiple"] is False
        token = options["handle_token"]
        sender_path = sender.removeprefix(":").replace(".", "_")
        handle = f"{PATH}/request/{sender_path}/{token}"
        invocation.return_value(GLib.Variant("(o)", (handle,)))
        bus.emit_signal(sender, handle, "org.freedesktop.portal.Request", "Response",
                        GLib.Variant("(ua{sv})", (0, {"uris": GLib.Variant("as", [folder.as_uri()])})))
        print("OpenFile directory=true, multiple=false; returned the fixture URI", flush=True)

    connection.register_object(PATH, iface, open_file,
                               lambda *_: GLib.Variant("u", 4), None)
    Gio.bus_own_name_on_connection(connection, NAME, Gio.BusNameOwnerFlags.NONE,
                                   lambda *_: print("Ready", flush=True), None)
    GLib.MainLoop().run()


if __name__ == "__main__":
    main()
