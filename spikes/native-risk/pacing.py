#!/usr/bin/python3
"""Present-time feedback; tracing is separate from the CPU measurement."""
import json, os, re, subprocess, time
from pathlib import Path
assert os.environ.get('PP_HEADLESS')=='1'
def load(): return float(Path('/proc/loadavg').read_text().split()[0])
while True:
    while load()>=8:
        print('waiting for load below 8:',load(),flush=True); time.sleep(10)
    loads=[load()]
    with open('spikes/native-risk/proof/pacing-wayland.log','w') as trace:
        p=subprocess.Popen(['target/native-risk/debug/patina-native-risk'],env=dict(os.environ,SLINT_BACKEND='winit-skia-vulkan',PP_SPECTRUM_MODE='rect',WAYLAND_DEBUG='1'),stdout=trace,stderr=trace)
        try:
            time.sleep(4); trace.write('PACE_MARK start\n'); trace.flush()
            for _ in range(20): time.sleep(.5); loads.append(load())
            trace.write('PACE_MARK end\n'); trace.flush()
        finally:
            p.terminate(); p.wait(timeout=10)
    if max(loads)<8: break
    print('load exceeded limit; retrying:',max(loads),flush=True)
pattern=re.compile(r'wp_presentation_feedback#\d+\.presented\((\d+), (\d+), (\d+), (\d+),')
frames=[]; active=False
for line in Path('spikes/native-risk/proof/pacing-wayland.log').read_text(errors='replace').splitlines():
    if 'PACE_MARK start' in line: active=True
    elif 'PACE_MARK end' in line: active=False
    elif active and (m:=pattern.search(line)):
        hi,lo,ns,refresh=map(int,m.groups()); frames.append((((hi<<32)|lo)*1_000_000_000+ns,refresh))
intervals=[(b[0]-a[0],b[1]) for a,b in zip(frames,frames[1:]) if b[0]>a[0] and b[1]>0]
if not intervals: raise SystemExit('no compositor presentation feedback in measurement')
result={'renderer':'skia-vulkan','mode':'rect','seconds':10,'presentations':len(frames),'refresh_ns':sorted({r for _,r in frames}), 'median_interval_ms':round(sorted(d for d,_ in intervals)[len(intervals)//2]/1e6,3), 'on_time_percent':round(100*sum(d<=1.5*r for d,r in intervals)/len(intervals),2),'load_max':max(loads),'note':'Intrusive WAYLAND_DEBUG trace; on time means interval <= 1.5 compositor refresh periods.'}
Path('spikes/native-risk/proof/pacing.json').write_text(json.dumps(result,indent=2)+'\n'); print(json.dumps(result),flush=True)
