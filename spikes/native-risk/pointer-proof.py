#!/usr/bin/python3
"""Target the Slint surface from Wayland's actual pointer-local coordinates."""
import os, re, subprocess, time, gi
assert os.environ.get('PP_HEADLESS')=='1'
gi.require_version('Gio','2.0'); gi.require_version('Atspi','2.0')
from gi.repository import Gio, GLib, Atspi
children=[]
def start(cmd,**kw):
    p=subprocess.Popen(cmd,**kw); children.append(p); return p
try:
    start(['/usr/libexec/at-spi-bus-launcher','--launch-immediately']); time.sleep(2)
    subprocess.run(['gdbus','call','--session','--dest','org.a11y.Bus','--object-path','/org/a11y/bus','--method','org.freedesktop.DBus.Properties.Set','org.a11y.Status','IsEnabled','<true>'],check=True)
    start(['/usr/libexec/at-spi2-registryd']); time.sleep(1)
    with open('spikes/native-risk/proof/pointer-wayland.log','w') as trace:
        start(['target/native-risk/debug/patina-native-risk'],env=dict(os.environ,NO_AT_BRIDGE='0',WAYLAND_DEBUG='1'),stdout=trace,stderr=trace)
        time.sleep(4)
        Atspi.init()
        def find(node):
            if node.get_name()=='Patina native risk proof': return node
            for i in range(node.get_child_count()):
                child=node.get_child_at_index(i)
                if child:
                    hit=find(child)
                    if hit: return hit
        frame=find(Atspi.get_desktop(0)); assert frame
        def rect():
            r=frame.get_component_iface().get_extents(Atspi.CoordType.SCREEN)
            return r.width,r.height
        bus=Gio.bus_get_sync(Gio.BusType.SESSION,None); name='org.gnome.Mutter.RemoteDesktop'; iface=name+'.Session'
        path,=bus.call_sync(name,'/org/gnome/Mutter/RemoteDesktop',name,'CreateSession',None,None,0,5000,None).unpack()
        def call(method,args=None): return bus.call_sync(name,path,iface,method,args,None,0,5000,None)
        reader=open('spikes/native-risk/proof/pointer-wayland.log'); reader.seek(0,2); local=None
        def update():
            data=reader.read(); found=None; left=False
            for line in data.splitlines():
                if re.search(r'wl_pointer#\d+\.leave\(',line): left=True; found=None
                m=re.search(r'wl_pointer#\d+\.(?:enter\(\d+, wl_surface#\d+, |motion\(\d+, )([\d.]+), ([\d.]+)\)',line)
                if m: found=(float(m.group(1)),float(m.group(2))); left=False
            return found,left
        def move(dx,dy):
            call('NotifyPointerMotionRelative',GLib.Variant('(dd)',(float(dx),float(dy)))); time.sleep(.06)
            return update()
        def locate():
            move(-10000,-10000)
            for row in range(12):
                for col in range(13):
                    found,_=move(150 if row%2==0 else -150,0)
                    if found: return found
                found,_=move(0,100)
                if found: return found
            raise RuntimeError('could not find surface under virtual pointer')
        def position(tx,ty):
            loc=locate()
            for _ in range(4):
                found,left=move(tx-loc[0],ty-loc[1])
                if left: loc=locate(); continue
                if found: loc=found
                if abs(tx-loc[0])<3 and abs(ty-loc[1])<3: return loc
            raise RuntimeError(f'cannot target {tx},{ty}: {loc}')
        def button(state,code=272):
            call('NotifyPointerButton',GLib.Variant('(ib)',(code,state))); time.sleep(.08); return update()
        def mark(s): trace.write('PROOF_MARK '+s+'\n'); trace.flush(); print(s,flush=True)
        call('Start'); time.sleep(.5)
        w,h=rect(); start=position(w//2,24); mark('drag'); button(True); move(80,55); after=button(False); time.sleep(.4); print('drag local',start,'after release',after,flush=True)
        w,h=rect(); position(w//2,24); mark('double-click'); button(True); button(False); button(True); button(False); time.sleep(.5)
        print('after double-click',rect(),flush=True)
        if os.environ.get('PP_DOUBLE_ONLY') == '1':
            w,h=rect(); position(w//2,24); mark('double-click-restore'); button(True); button(False); button(True); button(False); time.sleep(.5)
            print('after restore',rect(),flush=True)
            call('Stop')
            raise SystemExit(0)
        for label,fx,fy,dx,dy in [('north',.5,0,0,-30),('south',.5,1,0,30),('west',0,.5,-30,0),('east',1,.5,30,0),('northwest',0,0,-25,-25),('northeast',1,0,25,-25),('southwest',0,1,-25,25),('southeast',1,1,25,25)]:
            w,h=rect(); x=2 if fx==0 else w-3 if fx==1 else w//2; y=2 if fy==0 else h-3 if fy==1 else h//2
            print('target',label,w,h,position(x,y),flush=True); mark(label); button(True); move(dx,dy); button(False); time.sleep(.4)
        w,h=rect(); position(w//2,24); mark('menu'); button(True,273); button(False,273); time.sleep(.4)
        call('Stop'); reader.close()
finally:
    for p in reversed(children):
        if p.poll() is None: p.terminate(); p.wait(timeout=5)
