# Benchmark summary

```json
{
  "name": "blitz",
  "window_size_requested": "1280x800",
  "headless_mode_requested": "1920x1200@180",
  "load_preflight": {
    "start": 1.74,
    "end": 1.74,
    "waited_seconds": 0.0
  },
  "first_frame_seconds": 3.661,
  "first_frame_load": 1.74,
  "scenarios": {
    "fling": {
      "peak_pss_mib": 127.1,
      "stable_pss_mib": 127.1,
      "mean_cpu_percent": 2.86,
      "peak_cpu_percent": 3.94,
      "load_max": 2.45
    },
    "idle-albums": {
      "peak_pss_mib": 126.7,
      "stable_pss_mib": 126.4,
      "mean_cpu_percent": 0.26,
      "peak_cpu_percent": 2.95,
      "load_max": 1.84
    },
    "now-playing-spectrum": {
      "peak_pss_mib": 129.5,
      "stable_pss_mib": 129.4,
      "mean_cpu_percent": 0.15,
      "peak_cpu_percent": 0.99,
      "load_max": 3.38
    },
    "post-cycles": {
      "peak_pss_mib": 134.1,
      "stable_pss_mib": 134.1,
      "mean_cpu_percent": 0.0,
      "peak_cpu_percent": 0.0,
      "load_max": 1.29
    }
  },
  "toolkit_metrics": null,
  "load_max": 3.38,
  "eligible_load_lt_8": true,
  "samples": 154,
  "csv": "bench-results/blitz.csv"
}
```
