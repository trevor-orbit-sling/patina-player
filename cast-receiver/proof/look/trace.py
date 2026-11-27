"""Record steady playback (including the clock) after the cover and fonts settle."""
import base64
from collections import Counter
import gzip
import json
import os
import time


def measure(output, inspect_events):
    from browser_harness.helpers import cdp, drain_events, js

    cdp("DOM.enable")
    root = cdp("DOM.getDocument")["root"]["nodeId"]
    node = cdp("DOM.querySelector", nodeId=root, selector=".backdrop")["nodeId"]
    backend = cdp("DOM.describeNode", nodeId=node)["node"]["backendNodeId"]
    cdp("LayerTree.enable")
    time.sleep(.2)

    def drain():
        events = drain_events()
        inspect_events(events)
        return events

    def layers(events):
        return [layer for event in events if event["method"] == "LayerTree.layerTreeDidChange"
                for layer in event["params"].get("layers", []) if layer.get("backendNodeId") == backend]

    layer = layers(drain())[-1]
    reasons = cdp("LayerTree.compositingReasons", layerId=layer["layerId"])
    cdp("Tracing.start", categories="devtools.timeline,blink.user_timing,disabled-by-default-devtools.timeline.frame",
        transferMode="ReturnAsStream")
    transforms = js("""new Promise(resolve => {
      const art = document.querySelector('.backdrop'), poses = [];
      function frame() {
        performance.mark('patina-frame-' + poses.length);
        poses.push(getComputedStyle(art).transform);
        if (poses.length < 41) requestAnimationFrame(frame);
        else resolve(poses);
      }
      requestAnimationFrame(frame);
    })""")
    cdp("Tracing.end")
    events = []
    stream = None
    for _ in range(100):
        events.extend(drain())
        stream = next((e["params"]["stream"] for e in events if e["method"] == "Tracing.tracingComplete"), None)
        if stream: break
        time.sleep(.02)
    assert stream, "Missing DevTools trace stream"
    chunks = []
    while True:
        chunk = cdp("IO.read", handle=stream, size=262144)
        chunks.append(base64.b64decode(chunk["data"]) if chunk.get("base64Encoded") else chunk["data"].encode())
        if chunk["eof"]: break
    cdp("IO.close", handle=stream)
    cdp("LayerTree.disable")
    trace = b"".join(chunks)
    records = json.loads(trace)["traceEvents"]
    marks = sorted(e["ts"] for e in records if e["name"].startswith("patina-frame-"))
    assert len(marks) == len(transforms) and transforms[0] != transforms[-1]
    in_window = [e for e in records if marks[0] <= e["ts"] < marks[-1]]
    counts = Counter(e["name"] for e in in_window)
    quiet = sum(not any(a <= e["ts"] < b and e["name"] in {"Paint", "Layout"} for e in in_window)
                for a, b in zip(marks, marks[1:]))
    observed = [layer, *layers(events)]
    assert {l["layerId"] for l in observed} == {layer["layerId"]}
    layer_paints = sum(e["method"] == "LayerTree.layerPainted" and
                       e["params"]["layerId"] == layer["layerId"] for e in events)
    report = {
        "chromium": cdp("Browser.getVersion")["product"], "headless": True,
        "viewport": js("[innerWidth, innerHeight]"), "load_average": os.getloadavg(),
        "intervals": len(marks) - 1, "intervals_without_layout_or_paint": quiet,
        "page_layouts": counts["Layout"], "page_paints": counts["Paint"],
        "backdrop_backend_node": backend, "backdrop_layer": layer["layerId"],
        "backdrop_draws_content": layer["drawsContent"], "compositing_reasons": reasons["compositingReasons"],
        "backdrop_layer_paint_count_before": layer["paintCount"],
        "backdrop_layer_paint_count_after": observed[-1]["paintCount"],
        "backdrop_layer_painted_events": layer_paints,
        "transform_start": transforms[0], "transform_end": transforms[-1],
    }
    assert quiet and not layer_paints and observed[-1]["paintCount"] == layer["paintCount"], report
    (output / "ken-burns.trace.json.gz").write_bytes(gzip.compress(trace, mtime=0))
    (output / "ken-burns.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"Ken Burns: {len(marks)-1} frame intervals, {quiet} without layout or paint; "
          f'{counts["Layout"]} page layouts, {counts["Paint"]} page paints, {layer_paints} backdrop paints')
