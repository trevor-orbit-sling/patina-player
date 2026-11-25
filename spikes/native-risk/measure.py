#!/usr/bin/python3
"""Wait for eligible load and measure 64 animated bands, CPU % of one core."""
import json, os, subprocess, time
from pathlib import Path
assert os.environ.get('PP_HEADLESS')=='1'
results=[]
label=os.environ.get('PP_RUN_LABEL', 'cpu')
renderers=os.environ.get('PP_RENDERERS', 'femtovg,skia-vulkan').split(',')
modes=os.environ.get('PP_MODES', 'rect,path,image').split(',')
def load(): return float(Path('/proc/loadavg').read_text().split()[0])
def ticks(pid):
    stat=Path(f'/proc/{pid}/stat').read_text().rsplit(')',1)[1].split()
    return int(stat[11])+int(stat[12])
for renderer in renderers:
    for mode in modes:
        while True:
            while load() >= 8:
                print('waiting for load below 8:',load(),flush=True); time.sleep(10)
            print('measuring',renderer,mode,'start load',load(),flush=True)
            env=dict(os.environ,SLINT_BACKEND='winit-'+renderer,PP_SPECTRUM_MODE=mode)
            proc=subprocess.Popen([os.environ.get('PP_RISK_BIN', 'target/native-risk/release/patina-native-risk')],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
            samples=[]
            try:
                time.sleep(4)
                if proc.poll() is not None: raise RuntimeError(f'{renderer}/{mode} failed: {proc.stderr.read().decode()}')
                start=time.monotonic(); initial=ticks(proc.pid); loads=[load()]
                while time.monotonic()-start < 15:
                    time.sleep(.5); loads.append(load())
                elapsed=time.monotonic()-start; cpu=100*(ticks(proc.pid)-initial)/os.sysconf('SC_CLK_TCK')/elapsed
                result={'renderer':renderer,'mode':mode,'seconds':round(elapsed,3),'cpu_percent_one_core':round(cpu,2),'load_max':max(loads),'eligible':max(loads)<8}
                print(json.dumps(result),flush=True)
                if result['eligible']:
                    results.append(result)
                    Path(f'spikes/native-risk/proof/{label}.json').write_text(json.dumps(results,indent=2)+'\n')
                    break
                print('load exceeded limit; retrying',flush=True)
            finally:
                proc.terminate(); proc.wait(timeout=10)
