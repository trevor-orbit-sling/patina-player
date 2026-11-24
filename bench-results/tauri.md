# Benchmark summary

```json
{
  "name": "tauri",
  "headless_mode_requested": "1920x1200@180",
  "load_preflight": {
    "start": 3.39,
    "end": 3.39,
    "waited_seconds": 0.0
  },
  "first_frame_seconds": 3.285,
  "first_frame_load": 3.27,
  "scenarios": {
    "fling": {
      "peak_pss_mib": 389.7,
      "stable_pss_mib": 389.6,
      "mean_cpu_percent": 0.98,
      "peak_cpu_percent": 1.96,
      "load_max": 3.5
    },
    "idle-albums": {
      "peak_pss_mib": 464.1,
      "stable_pss_mib": 390.9,
      "mean_cpu_percent": 2.66,
      "peak_cpu_percent": 14.56,
      "load_max": 3.54
    },
    "now-playing-spectrum": {
      "peak_pss_mib": 409.4,
      "stable_pss_mib": 318.1,
      "mean_cpu_percent": 13.12,
      "peak_cpu_percent": 21.84,
      "load_max": 17.36
    },
    "post-cycles": {
      "peak_pss_mib": 309.6,
      "stable_pss_mib": 305.3,
      "mean_cpu_percent": 1.35,
      "peak_cpu_percent": 3.86,
      "load_max": 17.23
    }
  },
  "toolkit_metrics": {
    "spectrum": {
      "elapsed_seconds": 121.8,
      "frames_received": 6047,
      "draws": 6030,
      "receive_fps": 49.6,
      "draw_fps": 49.5
    },
    "fling_rAF": {
      "rate_hz": 62.26226226226226,
      "on_time_percent": 100,
      "frames": 622,
      "median_ms": 16,
      "p95_ms": 17
    }
  },
  "load_max": 19.6,
  "eligible_load_lt_8": false,
  "samples": 151,
  "csv": "bench-results/tauri.csv"
}
```
