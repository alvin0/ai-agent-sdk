# Integration 12 offline transport and provider comparison

All timings are release-build milliseconds per operation, median of three process medians [range]. TS is the built 65bdc1d SDK. The P3 MCP runner uses 71 iterations after 18 warmups. Cold means a distinct connected catalog for each sample. Timings cover refresh, names and three or forty calls. The residual rows subtract paired in-memory peer timings. P2 checks full outputs and exact request bytes across all lanes, with 61 measured iterations. The provider control uses injected fetch and fresh registries, gpt-6-luna and the same 110 deterministic retry scripts after 20 warmups. It times each seed through the public report, including setup. No live calls or forced collections.

| Workload | TS | Native | TS/native | WASM | TS/WASM |
|---|---:|---:|---:|---:|---:|
| mcp-catalog-calls/12 total | 2.4602 [1.8180–2.7797] | 2.8026 [1.9531–2.8754] | 0.88× | 3.1101 [2.3887–3.3835] | 0.79× |
| mcp-catalog-calls-cold/12 total | 2.2561 [1.8418–2.7948] | 2.2698 [2.1996–2.9733] | 0.99× | 2.7611 [2.5081–3.5025] | 0.82× |
| mcp-catalog-calls/160 total | 9.6762 [8.0896–10.4841] | 11.0490 [8.5794–11.8849] | 0.88× | 12.6059 [9.2071–12.6883] | 0.77× |
| mcp-catalog-calls-cold/160 total | 9.6336 [8.0574–10.8532] | 8.9824 [7.6986–10.4487] | 1.07× | 11.3669 [8.5385–11.5983] | 0.85× |
| mcp-catalog-calls/12 residual | 1.4554 [1.0981–1.7842] | 1.8823 [1.3288–1.9933] | 0.77× | 2.2033 [1.7495–2.4085] | 0.66× |
| mcp-catalog-calls-cold/12 residual | 1.4287 [1.1405–1.7173] | 1.6714 [1.5711–1.9303] | 0.85× | 2.0034 [1.9446–2.4779] | 0.71× |
| mcp-catalog-calls/160 residual | 6.6431 [5.0692–6.7657] | 7.5281 [5.8352–8.1107] | 0.88× | 9.2629 [6.5145–9.3946] | 0.72× |
| mcp-catalog-calls-cold/160 residual | 6.0744 [5.2412–7.3102] | 6.2197 [5.4777–7.5738] | 0.98× | 8.3984 [6.0867–8.6598] | 0.72× |
| sse-typical | 1.6489 [1.3277–1.7012] | 1.6877 [1.5721–1.9746] | 0.98× | 1.5629 [1.5592–1.6246] | 1.06× |
| stream-typical | 4.9857 [4.9319–8.2645] | 3.7813 [3.6573–4.2709] | 1.32× | 3.9799 [3.9396–4.3769] | 1.25× |
| request-typical | 0.1028 [0.0920–0.1091] | 0.0585 [0.0391–0.0986] | 1.76× | 0.0600 [0.0415–0.0858] | 1.71× |
| request-frozen-typical | 0.0845 [0.0661–0.0884] | 0.0715 [0.0537–0.0930] | 1.18× | 0.0680 [0.0658–0.0709] | 1.24× |
| request-cold-typical | 0.0986 [0.0805–0.1161] | 0.1625 [0.1530–0.1987] | 0.61× | 0.1964 [0.1673–0.2331] | 0.50× |
| request-body-typical | 0.5330 [0.4621–0.7628] | 0.2832 [0.2630–0.4337] | 1.88× | 0.3201 [0.2859–0.4088] | 1.67× |
| request-body-frozen-typical | 0.6277 [0.5665–0.6755] | 0.3247 [0.2263–0.3592] | 1.93× | 0.3037 [0.2431–0.3442] | 2.07× |
| request-body-cold-typical | 0.6194 [0.6088–0.7638] | 0.5464 [0.4570–0.5584] | 1.13× | 0.4764 [0.4748–0.5497] | 1.30× |
| request-session-typical | 21.6369 [19.3789–25.0872] | 18.8324 [15.9781–20.0507] | 1.15× | 25.2327 [22.0553–27.9749] | 0.86× |
| embedMany-typical | 5.4706 [4.7954–6.5916] | 8.1583 [6.8174–9.2591] | 0.67× | 8.7251 [8.2420–9.8018] | 0.63× |
| sse-stress | 6.2452 [5.1295–6.4302] | 6.5334 [5.5081–6.7765] | 0.96× | 5.5595 [4.6175–5.9023] | 1.12× |
| stream-stress | 27.8308 [18.9903–28.0669] | 14.4292 [11.3309–15.1295] | 1.93× | 14.1359 [11.7460–14.3755] | 1.97× |
| request-stress | 0.4976 [0.3930–0.6708] | 0.3027 [0.2098–0.4445] | 1.64× | 0.2682 [0.2046–0.4035] | 1.86× |
| request-frozen-stress | 0.4726 [0.3957–0.6960] | 0.3323 [0.1699–0.3604] | 1.42× | 0.2531 [0.1770–0.3516] | 1.87× |
| request-cold-stress | 0.5623 [0.3953–0.7246] | 0.3735 [0.2499–0.4698] | 1.51× | 0.3822 [0.2624–0.4663] | 1.47× |
| request-body-stress | 2.7463 [2.1026–3.3282] | 1.2303 [0.9763–1.4734] | 2.23× | 1.2033 [0.9576–1.2051] | 2.28× |
| request-body-frozen-stress | 3.5585 [2.7409–3.9890] | 1.3101 [1.0401–1.5650] | 2.72× | 1.7080 [0.9922–1.7783] | 2.08× |
| request-body-cold-stress | 4.2944 [3.2252–4.6921] | 2.4567 [1.9905–2.8611] | 1.75× | 2.4520 [1.9328–2.5759] | 1.75× |
| request-session-stress | 48.5290 [39.4233–50.1122] | 31.0074 [23.3752–31.6462] | 1.57× | 37.8764 [29.3130–38.5422] | 1.28× |
| embedMany-stress | 54.6381 [41.5388–67.7347] | 70.8821 [50.0438–78.4363] | 0.77× | 69.5399 [48.6621–80.6913] | 0.79× |
| Copilot offline attempt lifecycle per seed | 5.7373 [4.7726–6.8012] | 15.4567 [14.1825–22.1683] | 0.37× | 18.7046 [17.0106–26.6600] | 0.31× |

The provider lanes agreed on 263 dispatches in 110 seeds. Each seed checked exchange count, matching start and end records, unique attempt IDs, status codes, dispatch states, final status and exact close counts. Cross-lane equality compares ordered attempt numbers, dispatch states, HTTP statuses and outcomes. Random identifiers and wall times are excluded.
