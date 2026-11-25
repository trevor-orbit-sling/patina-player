#!/usr/bin/python3
"""Compositor feedback, measured separately from CPU because tracing is intrusive."""
import json, os, re, subprocess, time
from pathlib import Path
assert os.environ.get('PP_HEADLESS')=='1'
def load(): return float(Path('/proc/loadavg').read_text().split()[0])
results={}
label=os.environ.get('PP_RUN_LABEL', 'pacing')
renderers=os.environ.get('PP_RENDERERS', 'femtovg,skia-vulkan').split(',')
modes=os.environ.get('PP_MODES', 'rect,path,image').split(',')
expected_frames=int(os.environ.get('PP_EXPECTED_HZ', '180')) * 10
for renderer, mode in ((r,m) for r in renderers for m in modes):
    while True:
        while load()>=8:
            print('waiting for load below 8:',load(),flush=True); time.sleep(10)
        loads=[load()]
        filename=f'spikes/native-risk/proof/{label}-{renderer}-{mode}.log'
        with open(filename,'w') as trace:
            p=subprocess.Popen([os.environ.get('PP_RISK_BIN', 'target/native-risk/release/patina-native-risk')],env=dict(os.environ,SLINT_BACKEND='winit-'+renderer,PP_SPECTRUM_MODE=mode,WAYLAND_DEBUG='1'),stdout=trace,stderr=trace)
            try:
                time.sleep(4); trace.write('PACE_MARK start\n'); trace.flush()
                for _ in range(20): time.sleep(.5); loads.append(load())
                trace.write('PACE_MARK end\n'); trace.flush()
            finally:
                p.terminate(); p.wait(timeout=10)
        if max(loads)<8: break
        print('load exceeded limit; retrying:',max(loads),flush=True)
    presented=re.compile(r'wp_presentation_feedback#\d+\.presented\((\d+), (\d+), (\d+), (\d+),')
    request=re.compile(r'wl_surface#\d+\.frame\(new id wl_callback#(\d+)\)')
    done=re.compile(r'wl_callback#(\d+)\.done\((\d+)\)')
    frames=[]; callbacks=[]; pending=set(); active=False
    for line in Path(filename).read_text(errors='replace').splitlines():
        if 'PACE_MARK start' in line: active=True
        elif 'PACE_MARK end' in line: active=False
        elif m:=request.search(line):
            if '{mesa' not in line: pending.add(int(m.group(1)))
        elif m:=done.search(line):
            ident,timestamp=map(int,m.groups())
            if ident in pending:
                pending.remove(ident)
                if active: callbacks.append(timestamp)
        elif active and (m:=presented.search(line)):
            hi,lo,ns,refresh=map(int,m.groups()); frames.append((((hi<<32)|lo)*1_000_000_000+ns,refresh))
    intervals=[(b[0]-a[0],b[1]) for a,b in zip(frames,frames[1:]) if b[0]>a[0] and b[1]>0]
    callback_deltas=[b-a for a,b in zip(callbacks,callbacks[1:]) if b>a]
    result={'seconds':10,'load_max':max(loads),'presentations':len(frames),'refresh_ns':sorted({r for _,r in frames}),
      'median_present_interval_ms':round(sorted(d for d,_ in intervals)[len(intervals)//2]/1e6,3) if intervals else None,
      'presentation_on_time_percent':round(100*sum(d<=1.5*r for d,r in intervals)/len(intervals),2) if intervals else None,
      'presentation_coverage_percent':round(100*len(frames)/expected_frames,2), 'slint_frame_callbacks':len(callbacks), 'callback_coverage_percent':round(100*len(callbacks)/expected_frames,2),'median_callback_interval_ms':sorted(callback_deltas)[len(callback_deltas)//2] if callback_deltas else None,
      'note':'WAYLAND_DEBUG is intrusive. On-time means <= 1.5 refresh periods among observed intervals; it does not count a final stall. Callback timestamps are milliseconds and are not presentation timestamps.'}
    results[f'{renderer}/{mode}']=result
    Path(f'spikes/native-risk/proof/{label}.json').write_text(json.dumps(results,indent=2)+'\n')
    print(renderer,mode,json.dumps(result),flush=True)
