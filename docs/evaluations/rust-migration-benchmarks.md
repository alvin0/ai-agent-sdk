# Rust migration live benchmarks

Times are medians in milliseconds across passing iterations. Stream and agent times are first text delta / total. Tokens are median input / output for generation and median input for SDK embedding. Passes are shown as passing / attempted. Dashes indicate unavailable measurements.

## Baseline (raw-HTTP embedding)

Baseline embedding time includes Copilot token exchange. Baseline embedding tokens are the median Copilot-reported input count.

| Date (UTC) | Git | Requested backend | Core / Responses | Generation model | Stream ms | Stream tokens | Stream passes | Agent ms | Agent tokens | Agent passes | Embedding ms | Embedding tokens | Dimensions | Embedding passes | Embedding surface | Status |
| --- | --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- |
| 2026-12-04T03:10:43.851Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 2460.19 / 2562.8 | 24 / 5 | 3 / 3 | 8083.58 / 8251.34 | 463 / 49 | 3 / 3 | 2329.4 | 63 | 1536 | 3 / 3 | raw-http (no Copilot SDK embedding adapter) | Passed |
| 2026-12-04T03:11:33.311Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 2083.52 / 2155.91 | 24 / 5 | 3 / 3 | 6464.97 / 6730.7 | 463 / 51 | 3 / 3 | 2332.71 | 63 | 1536 | 3 / 3 | raw-http (no Copilot SDK embedding adapter) | Passed |

## SDK embedding and endpoint control

Each iteration embeds the same eight inputs through the SDK runtime and one raw HTTP control request. Both timings exclude the shared Copilot token exchange.

| Date (UTC) | Git | Requested backend | Core / Responses | Generation model | Stream ms | Stream tokens | Stream passes | Agent ms | Agent tokens | Agent passes | SDK embedding ms | Endpoint control ms | SDK embedding tokens | Dimensions | SDK embedding passes | Endpoint control passes | Status |
| --- | --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 2026-12-04T03:16:22.549Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1791.69 / 1955.49 | 24 / 5 | 3 / 3 | 8172.27 / 8280.19 | 463 / 54 | 3 / 3 | 1951.58 | 1836.67 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T03:17:18.871Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 2561.11 / 2608.31 | 24 / 5 | 3 / 3 | 8338.56 / 8415.7 | 463 / 43 | 3 / 3 | 1834.95 | 1792.18 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T03:32:59.979Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1218.96 / 1253.13 | 24 / 5 | 3 / 3 | 5936.19 / 6067.95 | 463 / 44 | 3 / 3 | 1905.73 | 1937.68 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T04:14:42.509Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1205.47 / 1306.98 | 24 / 5 | 3 / 3 | 6346.81 / 6431.81 | 463 / 53 | 3 / 3 | 1947.02 | 1894.97 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T04:15:14.961Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1700.99 / 1780.45 | 24 / 5 | 3 / 3 | 3031.74 / 3165.37 | 463 / 28 | 3 / 3 | 1872.11 | 1871.99 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T05:37:24.358Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 2030.8 / 2112.12 | 24 / 5 | 3 / 3 | 5583.4 / 5665.47 | 463 / 50 | 3 / 3 | 1803.52 | 1869.24 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T05:37:58.833Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1232.59 / 1330.55 | 24 / 5 | 3 / 3 | 5190.77 / 5253.97 | 463 / 47 | 3 / 3 | 1893.19 | 1962.7 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T06:39:59.479Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1547.85 / 1759.93 | 24 / 5 | 3 / 3 | 6823.25 / 6959.33 | 463 / 54 | 3 / 3 | 1914.35 | 1840.71 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T06:40:35.551Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1364.08 / 1394.48 | 24 / 5 | 3 / 3 | 5709.96 / 5801.99 | 463 / 47 | 3 / 3 | 1847.69 | 1843.21 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T08:23:49.930Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1478.3 / 1545.17 | 24 / 5 | 3 / 3 | 6615 / 6770.05 | 463 / 52 | 3 / 3 | 1982.69 | 1812.14 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T08:24:35.641Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 2050.86 / 2173.45 | 24 / 5 | 3 / 3 | 8186.92 / 8383.31 | 463 / 49 | 3 / 3 | 1917.62 | 1924.15 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T10:05:56.347Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1364.17 / 1430.92 | 24 / 5 | 3 / 3 | 6020.39 / 6108.04 | 463 / 54 | 3 / 3 | 1854.2 | 1842.64 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T10:06:30.423Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1283.38 / 1396.86 | 24 / 5 | 3 / 3 | 5534.25 / 5626.39 | 463 / 58 | 3 / 3 | 1832.35 | 1853.15 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T12:32:24.702Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 2074.24 / 2265 | 24 / 5 | 3 / 3 | 5624.57 / 5752.02 | 463 / 56 | 3 / 3 | 1968.96 | 1774.42 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T12:33:06.219Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1569.39 / 1634.63 | 24 / 5 | 3 / 3 | 7116.54 / 7174.85 | 463 / 44 | 3 / 3 | 1927.58 | 1803.35 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T13:32:28.993Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 2341.1 / 2434.01 | 24 / 5 | 3 / 3 | 5920.36 / 6043.06 | 463 / 52 | 3 / 3 | 1900.32 | 1924.9 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T13:33:05.174Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1715.33 / 1782.61 | 24 / 5 | 3 / 3 | 4552.98 / 4748.39 | 463 / 44 | 3 / 3 | 2083.54 | 1847.29 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T14:59:15.955Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 2544.11 / 2629.58 | 24 / 5 | 3 / 3 | 3970.12 / 4152.59 | 463 / 28 | 3 / 3 | 1954.04 | 1806.98 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T14:59:56.950Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1867.39 / 1938.61 | 24 / 5 | 3 / 3 | 6558.56 / 6996.98 | 463 / 53 | 3 / 3 | 1869.31 | 1847.01 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T16:27:25.905Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1215 / 1332.39 | 24 / 5 | 3 / 3 | 7506.15 / 7717.45 | 463 / 57 | 3 / 3 | 1931.79 | 1871.91 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T16:28:06.261Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1930.08 / 2034.97 | 24 / 5 | 3 / 3 | 6359.85 / 6479.08 | 463 / 46 | 3 / 3 | 1926.23 | 1861.98 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T17:59:51.345Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1186.04 / 1229.91 | 24 / 5 | 3 / 3 | 5044.12 / 5128.62 | 463 / 52 | 3 / 3 | 1873.11 | 1849.4 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T18:00:26.279Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1388.95 / 1492.14 | 24 / 5 | 3 / 3 | 5429.95 / 5510.63 | 463 / 51 | 3 / 3 | 1826.8 | 1901.41 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T20:43:06.732Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1078.12 / 1251.29 | 24 / 5 | 3 / 3 | 2621.92 / 2713.18 | 463 / 28 | 3 / 3 | 2261.31 | 1787.13 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T20:43:40.604Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 986.46 / 1051.34 | 24 / 5 | 3 / 3 | 5159.26 / 5210.95 | 463 / 51 | 3 / 3 | 1812.52 | 1905.64 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T22:21:34.435Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1023.07 / 1081.77 | 24 / 5 | 3 / 3 | 5109.91 / 5171.56 | 463 / 53 | 3 / 3 | 1846.93 | 1751.41 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-04T22:22:06.291Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 945.29 / 1008.67 | 24 / 5 | 3 / 3 | 4433.6 / 4500.42 | 463 / 61 | 3 / 3 | 1970.52 | 1867.09 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T00:30:57.853Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1085.1 / 1153.48 | 24 / 5 | 3 / 3 | 4813.36 / 4896.94 | 463 / 59 | 3 / 3 | 1972.08 | 1832.41 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T00:31:31.550Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1335.08 / 1379.55 | 24 / 5 | 3 / 3 | 5107.83 / 5183.11 | 463 / 57 | 3 / 3 | 1927.82 | 1820.88 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T03:40:30.373Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1632.31 / 1688.93 | 24 / 5 | 3 / 3 | 6863.54 / 6957.43 | 463 / 49 | 3 / 3 | 1840.16 | 1775.38 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T03:41:06.809Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1709.21 / 1792.44 | 24 / 5 | 3 / 3 | 5818.69 / 5885.25 | 463 / 53 | 3 / 3 | 1879.38 | 1798.61 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T05:08:00.789Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1160.3 / 1231.9 | 24 / 5 | 3 / 3 | 4824.44 / 4909.33 | 463 / 44 | 3 / 3 | 1925.28 | 1853.01 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T05:08:33.911Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1239.04 / 1485.91 | 24 / 5 | 3 / 3 | 5200.9 / 5280.23 | 463 / 56 | 3 / 3 | 1932.95 | 1781.55 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T06:47:13.729Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1093.09 / 1162.09 | 24 / 5 | 3 / 3 | 4829.22 / 4901.09 | 463 / 55 | 3 / 3 | 1884.95 | 1800.43 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T06:47:57.774Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1655.57 / 1758.42 | 24 / 5 | 3 / 3 | 6225.04 / 6303.88 | 463 / 46 | 3 / 3 | 1947.65 | 1799.29 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T08:41:22.394Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1192.17 / 1254.59 | 24 / 5 | 3 / 3 | 6874.96 / 6977.69 | 463 / 47 | 3 / 3 | 1993.97 | 1798.23 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T08:42:01.941Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1326.15 / 1422.64 | 24 / 5 | 3 / 3 | 6360.5 / 6616.78 | 463 / 59 | 3 / 3 | 1951.59 | 1825.71 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T16:18:18.639Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 3350.99 / 3507.03 | 24 / 5 | 3 / 3 | 5513.63 / 5689.43 | 463 / 49 | 3 / 3 | 2702.52 | 1828.47 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T16:19:03.593Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1645.74 / 1700.25 | 24 / 5 | 3 / 3 | 6025.93 / 6305.78 | 463 / 56 | 3 / 3 | 2483.49 | 1865.29 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T17:33:45.717Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1487.13 / 1568.36 | 24 / 5 | 3 / 3 | 6312.77 / 6420 | 463 / 52 | 3 / 3 | 2093.91 | 1801.99 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T17:34:21.882Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1265.64 / 1324.14 | 24 / 5 | 3 / 3 | 6380.39 / 6452.65 | 463 / 48 | 3 / 3 | 1929.34 | 1776.88 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T19:03:24.908Z | 6cacde0 (dirty) | auto | native / native | gpt-6-luna | 1273.37 / 1314.96 | 24 / 5 | 3 / 3 | 5306.91 / 5378.99 | 463 / 56 | 3 / 3 | 1864.18 | 1750.31 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
| 2026-12-05T19:03:58.345Z | 6cacde0 (dirty) | wasm | wasm / wasm | gpt-6-luna | 1508.48 / 1565.2 | 24 / 5 | 3 / 3 | 4633.46 / 4730.25 | 463 / 56 | 3 / 3 | 1891.01 | 1786.52 | 63 | 1536 | 3 / 3 | 3 / 3 | Passed |
