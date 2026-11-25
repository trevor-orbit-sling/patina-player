#!/usr/bin/python3
"""Probe a private IBus composition engine (not the Slint text-input bridge)."""
import os, gi, time
assert os.environ.get('PP_HEADLESS') == '1'
gi.require_version('IBus','1.0')
from gi.repository import IBus, GLib
IBus.init()
bus=IBus.Bus.new()
assert bus.is_connected(), 'private IBus unavailable'
context=bus.create_input_context('patina-native-risk-proof')
assert context
context.set_capabilities(IBus.Capabilite.PREEDIT_TEXT | IBus.Capabilite.FOCUS)
context.connect('update-preedit-text',lambda _,text,pos,visible: print('preedit',repr(text.get_text()),pos,visible,flush=True))
context.connect('commit-text',lambda _,text: print('commit',repr(text.get_text()),flush=True))
context.set_engine('m17n:vi:telex')
context.focus_in()
loop=GLib.MainLoop()
def type_text():
    for ch in 'aa ':
        print('key',repr(ch),'handled',context.process_key_event(ord(ch),0,0),flush=True)
    GLib.timeout_add(1000,lambda: (loop.quit(),False)[1])
    return False
GLib.timeout_add(2000,type_text)
loop.run()
context.focus_out()
