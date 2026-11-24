# Benchmark summary

```json
{
  "name": "iced",
  "window_size_requested": "1280x800",
  "headless_mode_requested": "1920x1200@180",
  "load_preflight": {
    "start": 1.41,
    "end": 1.41,
    "waited_seconds": 0.0
  },
  "first_frame_seconds": 0.36,
  "first_frame_load": 1.41,
  "scenarios": {
    "fling": {
      "peak_pss_mib": 102.9,
      "stable_pss_mib": 102.9,
      "mean_cpu_percent": 36.52,
      "peak_cpu_percent": 43.37,
      "load_max": 1.79
    },
    "idle-albums": {
      "peak_pss_mib": 102.9,
      "stable_pss_mib": 102.8,
      "mean_cpu_percent": 0.13,
      "peak_cpu_percent": 1.96,
      "load_max": 1.75
    },
    "now-playing-spectrum": {
      "peak_pss_mib": 104.0,
      "stable_pss_mib": 103.8,
      "mean_cpu_percent": 4.51,
      "peak_cpu_percent": 5.91,
      "load_max": 1.56
    },
    "post-cycles": {
      "peak_pss_mib": 103.8,
      "stable_pss_mib": 103.8,
      "mean_cpu_percent": 0.0,
      "peak_cpu_percent": 0.0,
      "load_max": 1.61
    }
  },
  "toolkit_metrics": null,
  "load_max": 1.79,
  "eligible_load_lt_8": true,
  "samples": 154,
  "csv": "bench-results/iced.csv"
}
```
