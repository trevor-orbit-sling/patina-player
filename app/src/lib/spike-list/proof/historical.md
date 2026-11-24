# Original runs under the revised rule

The independent idle control measured exactly 10,000 ms over 600 intervals. Late means strictly greater than 25 ms. All 13 saved scrolling traces had zero frames with missing visible data.

| Run | Frames | Late | On time | Rate (Hz) | Verdict |
|---|---:|---:|---:|---:|---|
| [cold-dev-list](historical-dev-traces.json.gz) | 504 | 14 | 97.22% | 50.35 | Fail |
| [cold-dev-grid](historical-dev-traces.json.gz) | 597 | 5 | 99.16% | 59.69 | Pass |
| [steady-baseline-list](historical-dev-traces.json.gz) | 596 | 7 | 98.83% | 59.58 | Fail |
| [steady-baseline-grid](historical-dev-traces.json.gz) | 600 | 0 | 100.00% | 59.96 | Pass |
| [dev-reload-list](historical-dev-traces.json.gz) | 601 | 0 | 100.00% | 60.00 | Pass |
| [optimized-list](optimized-list.json) | 600 | 0 | 100.00% | 60.00 | Pass |
| [optimized-grid](optimized-grid.json) | 600 | 0 | 100.00% | 59.98 | Pass |
| [matched-before-list](matched-before-list.json) | 600 | 0 | 100.00% | 60.00 | Pass |
| [matched-before-grid](matched-before-grid.json) | 550 | 25 | 95.45% | 54.95 | Fail |
| [repeat-before-list](repeat-before-list.json) | 600 | 1 | 99.83% | 59.96 | Pass |
| [repeat-before-grid](repeat-before-grid.json) | 600 | 0 | 100.00% | 60.00 | Pass |
| [repeat-optimized-list](repeat-optimized-list.json) | 597 | 5 | 99.16% | 59.69 | Pass |
| [repeat-optimized-grid](repeat-optimized-grid.json) | 582 | 26 | 95.53% | 58.18 | Fail |

The original eight timed production-frontend runs are linked individually. The other five development traces are keyed by their original filename in the compressed JSON. [Filename mapping and exact scores](historical-rescore.json) · [Idle control](idle-control.json)
