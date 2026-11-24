# Benchmark summary

```json
{
  "name": "slint",
  "window_size_requested": "1280x800",
  "headless_mode_requested": "1920x1200@180",
  "load_preflight": {
    "start": 1.0,
    "end": 1.0,
    "waited_seconds": 0.0
  },
  "first_frame_seconds": 0.355,
  "first_frame_load": 1.0,
  "scenarios": {
    "fling": {
      "peak_pss_mib": 77.1,
      "stable_pss_mib": 77.1,
      "mean_cpu_percent": 16.96,
      "peak_cpu_percent": 20.72,
      "load_max": 1.44
    },
    "idle-albums": {
      "peak_pss_mib": 75.7,
      "stable_pss_mib": 75.7,
      "mean_cpu_percent": 0.07,
      "peak_cpu_percent": 0.99,
      "load_max": 1.3
    },
    "now-playing-spectrum": {
      "peak_pss_mib": 78.1,
      "stable_pss_mib": 76.5,
      "mean_cpu_percent": 10.47,
      "peak_cpu_percent": 11.84,
      "load_max": 2.13
    },
    "post-cycles": {
      "peak_pss_mib": 77.3,
      "stable_pss_mib": 77.3,
      "mean_cpu_percent": 0.0,
      "peak_cpu_percent": 0.0,
      "load_max": 1.87
    }
  },
  "toolkit_metrics": null,
  "load_max": 2.13,
  "eligible_load_lt_8": true,
  "samples": 154,
  "csv": "bench-results/slint.csv"
}
```
