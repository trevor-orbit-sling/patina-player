#!/usr/bin/python3
"""Inspect title buttons against a fake Settings portal on the private bus."""
import os,subprocess,time,gi
assert os.environ.get('PP_HEADLESS')=='1'
gi.require_version('Atspi','2.0')
from gi.repository import Atspi
children=[]
def start(cmd,**kw):
    p=subprocess.Popen(cmd,**kw); children.append(p); return p
try:
    start(['/usr/libexec/at-spi-bus-launcher','--launch-immediately']); time.sleep(2)
    subprocess.run(['gdbus','call','--session','--dest','org.a11y.Bus','--object-path','/org/a11y/bus','--method','org.freedesktop.DBus.Properties.Set','org.a11y.Status','IsEnabled','<true>'],check=True)
    start(['/usr/libexec/at-spi2-registryd']); time.sleep(1)
    portal=start(['spikes/native-risk/fake-portal.py'],env=dict(os.environ,PP_FAKE_LAYOUT='close:minimize,maximize')); time.sleep(1)
    app=start(['target/native-risk/debug/patina-native-risk'],env=dict(os.environ,NO_AT_BRIDGE='0')); time.sleep(4)
    Atspi.init()
    def walk(node):
        yield node
        for i in range(node.get_child_count()):
            child=node.get_child_at_index(i)
            if child: yield from walk(child)
    frame=next(n for n in walk(Atspi.get_desktop(0)) if n.get_name()=='Patina native risk proof')
    names=[n.get_name() for n in walk(frame) if n.get_role_name() in ('button','push button')]
    print('portal layout close:minimize,maximize ->',names,flush=True)
    assert names[:3]==['close','minimize','maximize']
    app.terminate(); app.wait(timeout=5); time.sleep(1)
    app=start(['target/native-risk/debug/patina-native-risk'],env=dict(os.environ,NO_AT_BRIDGE='0',PP_TILING_WM='1')); time.sleep(4)
    frame=next(n for n in walk(Atspi.get_desktop(0)) if n.get_name()=='Patina native risk proof')
    names=[n.get_name() for n in walk(frame) if n.get_role_name() in ('button','push button')]
    print('tiling ->',names,flush=True)
    assert not any(n in names for n in ('close','minimize','maximize'))
finally:
    for p in reversed(children):
        if p.poll() is None: p.terminate(); p.wait(timeout=5)
