# Benchmark summary

```json
{
  "name": "tauri-neutral",
  "window_size_requested": "1280x800",
  "headless_mode_requested": "1920x1200@180",
  "load_preflight": {
    "start": 1.1,
    "end": 1.1,
    "waited_seconds": 0.0
  },
  "first_frame_seconds": 3.168,
  "first_frame_load": 1.1,
  "scenarios": {
    "fling": {
      "peak_pss_mib": 398.7,
      "stable_pss_mib": 398.7,
      "mean_cpu_percent": 0.88,
      "peak_cpu_percent": 1.96,
      "load_max": 1.0
    },
    "idle-albums": {
      "peak_pss_mib": 471.2,
      "stable_pss_mib": 404.6,
      "mean_cpu_percent": 1.83,
      "peak_cpu_percent": 7.83,
      "load_max": 1.1
    },
    "now-playing-spectrum": {
      "peak_pss_mib": 419.5,
      "stable_pss_mib": 419.3,
      "mean_cpu_percent": 6.57,
      "peak_cpu_percent": 10.78,
      "load_max": 1.75
    },
    "post-cycles": {
      "peak_pss_mib": 464.3,
      "stable_pss_mib": 462.0,
      "mean_cpu_percent": 0.59,
      "peak_cpu_percent": 0.98,
      "load_max": 1.36
    }
  },
  "toolkit_metrics": {
    "spectrum": {
      "elapsed_seconds": 121.2,
      "frames_received": 6029,
      "draws": 6029,
      "receive_fps": 49.8,
      "draw_fps": 49.8
    },
    "fling_rAF": {
      "rate_hz": 62.27472967561073,
      "on_time_percent": 100,
      "frames": 622,
      "median_ms": 16,
      "p95_ms": 17
    }
  },
  "load_max": 1.75,
  "eligible_load_lt_8": true,
  "samples": 153,
  "csv": "bench-results/tauri-neutral.csv"
}
```
