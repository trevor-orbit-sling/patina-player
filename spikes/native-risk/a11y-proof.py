#!/usr/bin/python3
"""Exercise AT-SPI only in the private session created by headless.sh."""
import os
import subprocess
import time
import gi
assert os.environ.get("PP_HEADLESS") == "1"
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi
launcher = subprocess.Popen(['/usr/libexec/at-spi-bus-launcher', '--launch-immediately'])
registry = app = None
try:
    time.sleep(2)
    subprocess.run(['gdbus', 'call', '--session', '--dest', 'org.a11y.Bus', '--object-path', '/org/a11y/bus', '--method', 'org.freedesktop.DBus.Properties.Set', 'org.a11y.Status', 'IsEnabled', '<true>'], check=True)
    registry = subprocess.Popen(['/usr/libexec/at-spi2-registryd'])
    time.sleep(1)
    app = subprocess.Popen(['target/native-risk/debug/patina-native-risk'], env=dict(os.environ, NO_AT_BRIDGE='0'))
    time.sleep(5)
    Atspi.init()
    def walk(node, depth=0):
        if depth > 12:
            return False
        try:
            name = node.get_name()
            role = node.get_role_name()
            print('  ' * depth + f'{role}: {name}', flush=True)
            if name == 'Accessibility test' and role in ('push button', 'button'):
                component = node.get_component_iface()
                print('grab_focus:', component.grab_focus(), flush=True)
                action = node.get_action_iface()
                print('actions:', [action.get_action_name(i) for i in range(action.get_n_actions())], flush=True)
                print('activate:', action.do_action(0), flush=True)
                return True
            return any(walk(node.get_child_at_index(i), depth + 1) for i in range(node.get_child_count()))
        except Exception as exc:
            print('query error:', exc, flush=True)
            return False
    found = walk(Atspi.get_desktop(0))
    time.sleep(1)
    if not found:
        raise SystemExit('button not found')
finally:
    for process in (app, registry, launcher):
        if process and process.poll() is None:
            process.terminate()
            process.wait(timeout=5)
