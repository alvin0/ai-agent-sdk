# MCP client lifecycle

P3 public release lanes, Node 24, 18 warmups then 71 samples per process. Timings include refresh, names and three or forty actual calls over the in-memory peer. Cold samples start with distinct connected catalogs. Construction, the initial list and connection close are outside the P3 interval. The SDK residual subtracts separately measured peer time. The ratios below divide the TS median by the candidate median. Cells show the median of three process medians in ms and their range.

## arch2

### Total

| Workload | TS | Native | TS/native | WASM | TS/WASM |
|---|---:|---:|---:|---:|---:|
| mcp-catalog-calls/12 | 2.059 [1.859–2.316] | 2.655 [2.463–2.822] | 0.78× | 3.173 [3.168–3.839] | 0.65× |
| mcp-catalog-calls-cold/12 | 1.536 [1.499–1.626] | 2.287 [2.112–2.289] | 0.67× | 2.527 [2.488–2.569] | 0.61× |
| mcp-catalog-calls/160 | 7.314 [7.254–7.593] | 8.321 [8.032–8.323] | 0.88× | 9.055 [8.893–12.318] | 0.81× |
| mcp-catalog-calls-cold/160 | 7.472 [7.410–7.655] | 7.896 [7.871–7.988] | 0.95× | 8.719 [8.618–9.003] | 0.86× |

### SDK residual

| Workload | TS | Native | TS/native | WASM | TS/WASM |
|---|---:|---:|---:|---:|---:|
| mcp-catalog-calls/12 | 1.251 [1.086–1.399] | 2.067 [1.860–2.112] | 0.61× | 2.582 [2.509–3.033] | 0.48× |
| mcp-catalog-calls-cold/12 | 0.963 [0.904–1.022] | 1.750 [1.622–1.765] | 0.55× | 2.066 [2.009–2.127] | 0.47× |
| mcp-catalog-calls/160 | 4.830 [4.770–4.913] | 5.813 [5.781–6.065] | 0.83× | 6.753 [6.470–8.921] | 0.72× |
| mcp-catalog-calls-cold/160 | 5.021 [5.007–5.089] | 5.759 [5.725–5.770] | 0.87× | 6.531 [6.442–6.647] | 0.77× |

### mcp-catalog-calls-cold/12

An instrumented debug iteration counts Js trait calls. Each cell is native / WASM. Open and close include the server and fixture registration. Calls includes both sides of the transport. The result is checked across both releases and TS. Locations are relative to rust/core/src/js_glue.

| Location | Open | Refresh | Calls | Close |
|---|---:|---:|---:|---:|
| **Total** | 1553 / 1838 | 256 / 307 | 104 / 125 | 367 / 440 |
| `mcp.rs` | 193 / 228 | 32 / 37 | 24 / 28 | 61 / 69 |
| `mcp_server/surface.rs` | 249 / 287 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs` | 222 / 272 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs` | 135 / 157 | 19 / 26 | 6 / 6 | 57 / 77 |
| `mcp/connection.rs` | 182 / 216 | 4 / 8 | 0 / 0 | 11 / 13 |
| `promise.rs` | 76 / 76 | 19 / 19 | 19 / 19 | 75 / 75 |
| `mcp/surface_catalog.rs` | 75 / 86 | 77 / 88 | 0 / 0 | 16 / 20 |
| `host_helpers/integration.rs` | 74 / 92 | 37 / 46 | 0 / 0 | 37 / 46 |
| `callback.rs` | 88 / 119 | 12 / 18 | 12 / 16 | 16 / 23 |
| `mcp_server.rs` | 54 / 54 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs` | 24 / 28 | 12 / 14 | 12 / 14 | 0 / 0 |
| `mcp/startup/generation.rs` | 41 / 47 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs` | 15 / 19 | 6 / 7 | 6 / 7 | 9 / 17 |
| `mcp/startup.rs` | 26 / 36 | 0 / 0 | 0 / 0 | 4 / 5 |
| `mcp/surface_tools.rs` | 16 / 16 | 14 / 14 | 0 / 0 | 2 / 2 |
| `mcp/surface_catalog_batch.rs` | 14 / 16 | 14 / 16 | 0 / 0 | 0 / 0 |
| `host_helpers.rs` | 14 / 14 | 7 / 7 | 0 / 0 | 7 / 7 |
| `mcp_server/calls/support.rs` | 24 / 26 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor.rs` | 11 / 11 | 0 / 0 | 0 / 0 | 11 / 11 |
| `executor/dispatch.rs` | 4 / 4 | 0 / 0 | 0 / 0 | 17 / 18 |
| `executor/effects.rs` | 4 / 6 | 0 / 0 | 0 / 0 | 11 / 17 |
| `mcp/close.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 16 / 18 |
| `mcp_server/calls/frame.rs` | 0 / 0 | 0 / 0 | 12 / 18 | 0 / 0 |
| `promise/deadline.rs` | 6 / 6 | 3 / 3 | 3 / 3 | 0 / 0 |
| `rust/wasm/src/js_glue.rs` | 0 / 16 | 0 / 4 | 0 / 2 | 0 / 1 |
| `mcp/operations.rs` | 0 / 0 | 0 / 0 | 10 / 12 | 0 / 0 |
| `host_effects/timers.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 7 / 9 |
| `mcp_server/calls.rs` | 5 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/owned.rs` | 1 / 1 | 0 / 0 | 0 / 0 | 3 / 4 |
| `host_effects.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 5 |
| `executor/errors.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |

| Location | Open | Refresh | Calls | Close |
|---|---:|---:|---:|---:|
| **Total** | 1553 / 1838 | 256 / 307 | 104 / 125 | 367 / 440 |
| `promise.rs:135 function` | 18 / 18 | 4 / 4 | 4 / 4 | 18 / 18 |
| `mcp.rs:92 get` | 21 / 21 | 6 / 6 | 2 / 2 | 14 / 14 |
| `mcp/surface.rs:14 get` | 33 / 33 | 2 / 2 | 2 / 2 | 1 / 1 |
| `host_helpers/integration.rs:35 get` | 16 / 16 | 8 / 8 | 0 / 0 | 8 / 8 |
| `mcp_server/surface.rs:17 get` | 29 / 29 | 0 / 0 | 0 / 0 | 0 / 0 |
| `callback.rs:42 call` | 22 / 22 | 0 / 0 | 4 / 4 | 2 / 2 |
| `host_helpers/integration.rs:94 function` | 12 / 12 | 6 / 6 | 0 / 0 | 6 / 6 |
| `host_helpers/integration.rs:95 call` | 12 / 12 | 6 / 6 | 0 / 0 | 6 / 6 |
| `host_helpers/integration.rs:97 set` | 12 / 12 | 6 / 6 | 0 / 0 | 6 / 6 |
| `mcp_server/surface.rs:106 set` | 24 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:110 get` | 24 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:117 set` | 24 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:12 get` | 18 / 18 | 2 / 2 | 1 / 1 | 2 / 2 |
| `mcp/surface.rs:13 get` | 18 / 18 | 2 / 2 | 1 / 1 | 2 / 2 |
| `mcp.rs:76 get` | 12 / 12 | 4 / 4 | 2 / 2 | 4 / 4 |
| `mcp.rs:77 get` | 12 / 12 | 4 / 4 | 2 / 2 | 4 / 4 |
| `mcp.rs:127 call` | 19 / 19 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp.rs:127 get` | 19 / 19 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp.rs:131 get` | 11 / 22 | 1 / 2 | 1 / 2 | 1 / 2 |
| `mcp.rs:133 get` | 11 / 22 | 1 / 2 | 1 / 2 | 1 / 2 |
| `callback.rs:26 function` | 9 / 9 | 6 / 6 | 0 / 0 | 5 / 5 |
| `callback.rs:27 call` | 9 / 9 | 6 / 6 | 0 / 0 | 5 / 5 |
| `mcp/connection.rs:47 set` | 20 / 20 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:41 set` | 16 / 16 | 2 / 2 | 2 / 2 | 0 / 0 |
| `mcp.rs:119 get` | 8 / 16 | 1 / 2 | 0 / 0 | 3 / 6 |
| `mcp_server.rs:16 get` | 18 / 18 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:22 get` | 18 / 18 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:23 get` | 18 / 18 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:99 get` | 12 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:101 get` | 12 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:96 get` | 12 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:124 observe_promise` | 7 / 7 | 1 / 1 | 1 / 1 | 9 / 9 |
| `mcp/connection.rs:47 call` | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:20 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:21 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:23 call` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:25 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:26 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:27 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `host_helpers.rs:29 get` | 8 / 8 | 4 / 4 | 0 / 0 | 4 / 4 |
| `host_helpers/integration.rs:35 call` | 8 / 8 | 4 / 4 | 0 / 0 | 4 / 4 |
| `mcp/operation_host.rs:9 get` | 8 / 8 | 4 / 4 | 4 / 4 | 0 / 0 |
| `promise.rs:184 call` | 7 / 7 | 2 / 2 | 2 / 2 | 5 / 5 |
| `mcp/connection.rs:47 get` | 7 / 23 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:15 get` | 15 / 15 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:16 get` | 15 / 15 | 0 / 0 | 0 / 0 | 0 / 0 |
| `callback.rs:38 function` | 11 / 11 | 0 / 0 | 2 / 2 | 1 / 1 |
| `callback.rs:42 get` | 0 / 22 | 0 / 0 | 0 / 4 | 0 / 2 |
| `callback.rs:45 get` | 11 / 11 | 0 / 0 | 2 / 2 | 1 / 1 |
| `callback.rs:45 new_instance` | 11 / 11 | 0 / 0 | 2 / 2 | 1 / 1 |
| `callback.rs:45 set` | 11 / 11 | 0 / 0 | 2 / 2 | 1 / 1 |
| `mcp.rs:100 get` | 6 / 6 | 0 / 0 | 1 / 1 | 7 / 7 |
| `mcp.rs:131 call` | 11 / 11 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp.rs:133 call` | 11 / 11 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp.rs:134 has` | 11 / 11 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp.rs:135 get` | 11 / 11 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp/surface_catalog.rs:197 set` | 7 / 7 | 7 / 7 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:41 set` | 7 / 7 | 7 / 7 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:27 call` | 14 / 14 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:27 get` | 14 / 14 | 0 / 0 | 0 / 0 | 0 / 0 |
| `host_helpers/integration.rs:33 get` | 4 / 8 | 2 / 4 | 0 / 0 | 2 / 4 |
| `host_helpers/integration.rs:95 get` | 0 / 12 | 0 / 6 | 0 / 0 | 0 / 6 |
| `mcp.rs:119 call` | 8 / 8 | 1 / 1 | 0 / 0 | 3 / 3 |
| `mcp/connection.rs:129 set` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:335 set` | 8 / 8 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp/connection.rs:81 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:232 call` | 4 / 4 | 4 / 4 | 0 / 0 | 4 / 4 |
| `mcp/surface_catalog.rs:232 get` | 2 / 6 | 2 / 6 | 0 / 0 | 2 / 6 |
| `mcp_server/surface.rs:100 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:104 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:104 new_instance` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:105 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:105 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:107 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:95 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:98 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:98 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:99 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:101 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:107 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:109 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:110 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:117 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:79 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:80 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:84 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:96 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:11 get` | 5 / 5 | 4 / 4 | 0 / 0 | 2 / 2 |
| `binding.rs:207 call` | 2 / 2 | 0 / 0 | 0 / 0 | 8 / 8 |
| `callback.rs:27 get` | 0 / 9 | 0 / 6 | 0 / 0 | 0 / 5 |
| `mcp/connection.rs:34 set` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:18 set` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:55 call` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:55 get` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:73 get` | 3 / 6 | 1 / 2 | 0 / 0 | 2 / 4 |
| `host_helpers/integration.rs:33 call` | 4 / 4 | 2 / 2 | 0 / 0 | 2 / 2 |
| `mcp.rs:96 set` | 3 / 3 | 0 / 0 | 0 / 0 | 5 / 5 |
| `mcp/connection.rs:48 set` | 8 / 8 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:196 call` | 4 / 4 | 2 / 2 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:198 call` | 4 / 4 | 2 / 2 | 0 / 0 | 1 / 1 |
| `mcp_server/calls/support.rs:46 get` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:49 get` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:62 set` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:195 set` | 3 / 3 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp.rs:38 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:43 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:44 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp/connection.rs:164 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:235 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:84 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:73 call` | 3 / 3 | 1 / 1 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:74 call` | 3 / 3 | 1 / 1 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:75 get` | 3 / 3 | 1 / 1 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:77 get` | 3 / 3 | 1 / 1 | 0 / 0 | 2 / 2 |
| `mcp_server/surface.rs:100 get` | 0 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:107 get` | 0 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:80 get` | 0 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:84 get` | 0 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:88 function` | 1 / 1 | 0 / 0 | 0 / 0 | 5 / 5 |
| `binding.rs:207 get` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 8 |
| `executor/dispatch.rs:61 get` | 1 / 1 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:61 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:62 get` | 1 / 1 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:86 get` | 1 / 1 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp.rs:104 get` | 3 / 3 | 0 / 0 | 1 / 1 | 1 / 1 |
| `mcp.rs:148 call` | 3 / 3 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp.rs:50 call` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:84 call` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:84 get` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp/close.rs:82 set` | 0 / 0 | 0 / 0 | 0 / 0 | 5 / 5 |
| `rust/wasm/src/js_glue.rs:80 call` | 0 / 7 | 0 / 2 | 0 / 1 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:80 get` | 0 / 7 | 0 / 2 | 0 / 1 | 0 / 0 |
| `executor/effects.rs:90 get` | 1 / 2 | 0 / 0 | 0 / 0 | 2 / 4 |
| `mcp_server/calls/frame.rs:36 get` | 0 / 0 | 0 / 0 | 3 / 6 | 0 / 0 |
| `binding.rs:189 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `binding.rs:189 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `binding.rs:202 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `binding.rs:202 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `binding.rs:216 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `callback.rs:15 function` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/effects.rs:172 get` | 1 / 1 | 0 / 0 | 0 / 0 | 3 / 3 |
| `executor/effects.rs:177 call` | 1 / 1 | 0 / 0 | 0 / 0 | 3 / 3 |
| `host_helpers.rs:26 get` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers.rs:27 get` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers.rs:28 get` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:129 function` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:135 call` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:136 set` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:27 set` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:46 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:73 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:73 new_instance` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:78 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:79 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:80 function` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:84 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:85 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:94 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/startup.rs:98 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:217 call` | 2 / 2 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:217 get` | 1 / 3 | 0 / 0 | 0 / 0 | 1 / 3 |
| `mcp/surface.rs:23 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:274 call` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp/surface.rs:95 call` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:192 set` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:42 get` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:77 call` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:82 get` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:89 set` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:112 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:112 get` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:140 set` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise/deadline.rs:18 function` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `promise/deadline.rs:29 observe_promise` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `promise/deadline.rs:36 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/connection.rs:196 get` | 0 / 4 | 0 / 2 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:198 get` | 0 / 4 | 0 / 2 | 0 / 0 | 0 / 1 |
| `executor/effects.rs:90 call` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/close.rs:55 set` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `mcp/connection.rs:135 call` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:356 set` | 2 / 2 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:357 get` | 2 / 2 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:46 get` | 1 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:63 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:173 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:15 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:105 call` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:112 call` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:113 call` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:142 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:23 get` | 1 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:274 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 5 |
| `mcp/surface.rs:56 get` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:74 get` | 0 / 3 | 0 / 1 | 0 / 0 | 0 / 2 |
| `mcp/surface_catalog.rs:212 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:227 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:229 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:233 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:233 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:235 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:236 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:237 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:26 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:39 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:11 get` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/frame.rs:24 get` | 0 / 0 | 0 / 0 | 3 / 3 | 0 / 0 |
| `mcp_server/calls/frame.rs:33 call` | 0 / 0 | 0 / 0 | 3 / 3 | 0 / 0 |
| `mcp_server/calls/frame.rs:36 call` | 0 / 0 | 0 / 0 | 3 / 3 | 0 / 0 |
| `mcp.rs:148 get` | 0 / 3 | 0 / 1 | 0 / 1 | 0 / 0 |
| `mcp.rs:50 get` | 0 / 1 | 0 / 1 | 0 / 1 | 0 / 2 |
| `mcp/startup/generation.rs:98 get` | 2 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:216 get` | 0 / 2 | 0 / 1 | 0 / 1 | 0 / 0 |
| `executor.rs:113 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:152 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:154 function` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:299 has` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:309 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:310 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:65 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:79 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:80 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:81 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:82 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/effects.rs:177 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 3 |
| `executor/owned.rs:64 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:135 get` | 0 / 2 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:171 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:182 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:182 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:256 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:351 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:78 get` | 0 / 2 | 0 / 1 | 0 / 1 | 0 / 0 |
| `mcp/operation_host.rs:84 get` | 0 / 2 | 0 / 1 | 0 / 1 | 0 / 0 |
| `mcp/operations.rs:201 get` | 0 / 0 | 0 / 0 | 2 / 2 | 0 / 0 |
| `mcp/operations.rs:28 set` | 0 / 0 | 0 / 0 | 2 / 2 | 0 / 0 |
| `mcp/startup.rs:24 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:39 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:98 get` | 0 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:101 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:14 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:155 call` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:177 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:5 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:9 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:96 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:142 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:216 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:223 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:224 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:227 function` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:230 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:259 set` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:308 call` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:308 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 3 |
| `mcp/surface.rs:95 get` | 0 / 2 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/surface_catalog.rs:103 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:106 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:107 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:110 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:112 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:117 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:119 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:133 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:135 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:138 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:142 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:15 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:17 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:177 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:190 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:191 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:198 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:199 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:200 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:201 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:204 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:217 call` | 0 / 0 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:219 set` | 0 / 0 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:26 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:29 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:31 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:34 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:35 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:35 function` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:36 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:43 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:47 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:49 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:50 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:55 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:57 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:77 get` | 0 / 2 | 0 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:83 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:87 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:90 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:98 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:26 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:39 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:40 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:56 function` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:60 function` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:64 function` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:171 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:176 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:31 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:207 function` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/owned.rs:192 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `host_effects/timers.rs:25 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `mcp/connection.rs:108 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:135 get` | 0 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operations.rs:204 get` | 0 / 0 | 0 / 0 | 1 / 2 | 0 / 0 |
| `mcp/startup/generation.rs:128 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:105 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:112 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:113 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:318 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `mcp_server/calls/frame.rs:33 get` | 0 / 0 | 0 / 0 | 0 / 3 | 0 / 0 |
| `mcp_server/calls/support.rs:77 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:130 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:26 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:18 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:303 call` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 1 |
| `executor/dispatch.rs:43 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/effects.rs:144 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:65 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:77 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:81 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/owned.rs:192 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects.rs:10 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects.rs:10 new_instance` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects.rs:11 function` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects.rs:28 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:25 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:30 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:31 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:44 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:47 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:55 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp.rs:40 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:40 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:41 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:47 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:56 get` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp.rs:57 get` | 0 / 0 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp.rs:60 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp.rs:88 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:101 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:108 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:113 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:114 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:34 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:72 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:72 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:78 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:10 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:108 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:143 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:143 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:15 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:185 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:19 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:19 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:20 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:21 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:22 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:22 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:23 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:239 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:253 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:255 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:257 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:259 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:262 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:263 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:29 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:352 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:352 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:5 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:52 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:55 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:55 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:6 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:64 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:67 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:71 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:79 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:8 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operations.rs:199 set` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/operations.rs:202 call` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/operations.rs:202 get` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/operations.rs:204 call` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/operations.rs:205 call` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/startup.rs:100 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:11 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:12 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:157 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:172 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:179 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:180 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:181 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:183 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:188 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:191 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:192 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:194 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:195 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:25 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:29 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:44 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:78 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:78 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:102 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:107 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:112 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:128 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:129 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:13 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:130 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:141 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:148 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:155 get` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:164 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:17 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:18 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:20 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:20 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:21 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:4 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:6 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:98 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:201 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:216 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:252 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:253 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:257 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:261 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:262 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:269 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:269 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:270 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:272 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:275 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:276 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:301 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:301 new_instance` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:305 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:307 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:312 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:316 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:318 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:319 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:335 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:336 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:337 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:339 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:341 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:342 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:39 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:54 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:55 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:58 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:59 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:177 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:34 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:35 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:90 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:40 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:17 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:17 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:19 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:68 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:77 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:118 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:128 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:130 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:135 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:135 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:136 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:137 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:138 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:172 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:173 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:175 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:177 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:181 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:181 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:26 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:105 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:12 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:125 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:126 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:158 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:18 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:42 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:48 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:69 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:8 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:188 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/dispatch.rs:43 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `executor/effects.rs:144 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `host_effects.rs:28 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `host_effects/timers.rs:44 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp.rs:47 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:88 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/close.rs:101 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/close.rs:34 call` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:185 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:262 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operations.rs:205 get` | 0 / 0 | 0 / 0 | 0 / 1 | 0 / 0 |
| `mcp/startup.rs:157 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:180 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/startup.rs:191 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:192 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:194 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:195 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:29 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:129 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:141 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:275 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:316 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:335 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:336 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:54 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:68 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:12 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |

### mcp-catalog-calls-cold/160

An instrumented debug iteration counts Js trait calls. Each cell is native / WASM. Open and close include the server and fixture registration. Calls includes both sides of the transport. The result is checked across both releases and TS. Locations are relative to rust/core/src/js_glue.

| Location | Open | Refresh | Calls | Close |
|---|---:|---:|---:|---:|
| **Total** | 7026 / 8347 | 256 / 307 | 252 / 347 | 363 / 435 |
| `mcp_server/surface_register.rs` | 2738 / 3380 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs` | 2765 / 3247 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs` | 498 / 498 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs` | 190 / 225 | 32 / 37 | 24 / 28 | 61 / 69 |
| `mcp/surface.rs` | 135 / 157 | 19 / 26 | 6 / 6 | 57 / 77 |
| `mcp/connection.rs` | 182 / 216 | 4 / 8 | 0 / 0 | 11 / 13 |
| `mcp_server/calls/frame.rs` | 0 / 0 | 0 / 0 | 160 / 240 | 0 / 0 |
| `promise.rs` | 76 / 76 | 19 / 19 | 19 / 19 | 75 / 75 |
| `mcp/surface_catalog.rs` | 75 / 86 | 77 / 88 | 0 / 0 | 16 / 20 |
| `host_helpers/integration.rs` | 74 / 92 | 37 / 46 | 0 / 0 | 37 / 46 |
| `callback.rs` | 88 / 119 | 12 / 18 | 12 / 16 | 16 / 23 |
| `mcp/operation_host.rs` | 24 / 28 | 12 / 14 | 12 / 14 | 0 / 0 |
| `mcp/startup/generation.rs` | 41 / 47 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs` | 15 / 19 | 6 / 7 | 6 / 7 | 9 / 17 |
| `mcp/startup.rs` | 26 / 36 | 0 / 0 | 0 / 0 | 4 / 5 |
| `mcp/surface_tools.rs` | 16 / 16 | 14 / 14 | 0 / 0 | 2 / 2 |
| `mcp/surface_catalog_batch.rs` | 14 / 16 | 14 / 16 | 0 / 0 | 0 / 0 |
| `host_helpers.rs` | 14 / 14 | 7 / 7 | 0 / 0 | 7 / 7 |
| `mcp_server/calls/support.rs` | 24 / 26 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor.rs` | 11 / 11 | 0 / 0 | 0 / 0 | 11 / 11 |
| `executor/dispatch.rs` | 4 / 4 | 0 / 0 | 0 / 0 | 17 / 18 |
| `executor/effects.rs` | 4 / 6 | 0 / 0 | 0 / 0 | 11 / 17 |
| `mcp/close.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 16 / 18 |
| `promise/deadline.rs` | 6 / 6 | 3 / 3 | 3 / 3 | 0 / 0 |
| `rust/wasm/src/js_glue.rs` | 0 / 16 | 0 / 4 | 0 / 2 | 0 / 1 |
| `mcp/operations.rs` | 0 / 0 | 0 / 0 | 10 / 12 | 0 / 0 |
| `host_effects/timers.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 7 / 9 |
| `mcp_server/calls.rs` | 5 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/owned.rs` | 1 / 1 | 0 / 0 | 0 / 0 | 3 / 4 |
| `executor/errors.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |

| Location | Open | Refresh | Calls | Close |
|---|---:|---:|---:|---:|
| **Total** | 7026 / 8347 | 256 / 307 | 252 / 347 | 363 / 435 |
| `mcp_server/surface.rs:17 get` | 325 / 325 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:106 set` | 320 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:110 get` | 320 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:117 set` | 320 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:99 get` | 160 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:101 get` | 160 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:96 get` | 160 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:16 get` | 166 / 166 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:22 get` | 166 / 166 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:23 get` | 166 / 166 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:15 get` | 163 / 163 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:16 get` | 163 / 163 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:27 call` | 162 / 162 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:27 get` | 162 / 162 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:100 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:104 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:104 new_instance` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:105 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:105 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:107 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:95 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:98 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:98 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:99 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:101 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:107 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:109 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:110 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:117 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:79 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:80 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:84 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:96 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:100 get` | 0 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:107 get` | 0 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:80 get` | 0 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:84 get` | 0 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/frame.rs:36 get` | 0 / 0 | 0 / 0 | 40 / 80 | 0 / 0 |
| `promise.rs:135 function` | 18 / 18 | 4 / 4 | 4 / 4 | 18 / 18 |
| `mcp.rs:92 get` | 21 / 21 | 6 / 6 | 2 / 2 | 14 / 14 |
| `mcp_server/calls/frame.rs:24 get` | 0 / 0 | 0 / 0 | 40 / 40 | 0 / 0 |
| `mcp_server/calls/frame.rs:33 call` | 0 / 0 | 0 / 0 | 40 / 40 | 0 / 0 |
| `mcp_server/calls/frame.rs:36 call` | 0 / 0 | 0 / 0 | 40 / 40 | 0 / 0 |
| `mcp/surface.rs:14 get` | 33 / 33 | 2 / 2 | 2 / 2 | 1 / 1 |
| `host_helpers/integration.rs:35 get` | 16 / 16 | 8 / 8 | 0 / 0 | 8 / 8 |
| `callback.rs:42 call` | 22 / 22 | 0 / 0 | 4 / 4 | 2 / 2 |
| `host_helpers/integration.rs:94 function` | 12 / 12 | 6 / 6 | 0 / 0 | 6 / 6 |
| `host_helpers/integration.rs:95 call` | 12 / 12 | 6 / 6 | 0 / 0 | 6 / 6 |
| `host_helpers/integration.rs:97 set` | 12 / 12 | 6 / 6 | 0 / 0 | 6 / 6 |
| `mcp/surface.rs:12 get` | 18 / 18 | 2 / 2 | 1 / 1 | 2 / 2 |
| `mcp/surface.rs:13 get` | 18 / 18 | 2 / 2 | 1 / 1 | 2 / 2 |
| `mcp.rs:76 get` | 12 / 12 | 4 / 4 | 2 / 2 | 4 / 4 |
| `mcp.rs:77 get` | 12 / 12 | 4 / 4 | 2 / 2 | 4 / 4 |
| `mcp.rs:127 call` | 19 / 19 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp.rs:127 get` | 19 / 19 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp.rs:131 get` | 11 / 22 | 1 / 2 | 1 / 2 | 1 / 2 |
| `mcp.rs:133 get` | 11 / 22 | 1 / 2 | 1 / 2 | 1 / 2 |
| `callback.rs:26 function` | 9 / 9 | 6 / 6 | 0 / 0 | 5 / 5 |
| `callback.rs:27 call` | 9 / 9 | 6 / 6 | 0 / 0 | 5 / 5 |
| `mcp/connection.rs:47 set` | 20 / 20 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:41 set` | 16 / 16 | 2 / 2 | 2 / 2 | 0 / 0 |
| `mcp_server/calls/frame.rs:33 get` | 0 / 0 | 0 / 0 | 0 / 40 | 0 / 0 |
| `mcp.rs:119 get` | 8 / 16 | 1 / 2 | 0 / 0 | 3 / 6 |
| `promise.rs:124 observe_promise` | 7 / 7 | 1 / 1 | 1 / 1 | 9 / 9 |
| `mcp/connection.rs:47 call` | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:20 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:21 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:23 call` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:25 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:26 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `promise.rs:27 get` | 7 / 7 | 2 / 2 | 2 / 2 | 6 / 6 |
| `host_helpers.rs:29 get` | 8 / 8 | 4 / 4 | 0 / 0 | 4 / 4 |
| `host_helpers/integration.rs:35 call` | 8 / 8 | 4 / 4 | 0 / 0 | 4 / 4 |
| `mcp/operation_host.rs:9 get` | 8 / 8 | 4 / 4 | 4 / 4 | 0 / 0 |
| `promise.rs:184 call` | 7 / 7 | 2 / 2 | 2 / 2 | 5 / 5 |
| `mcp/connection.rs:47 get` | 7 / 23 | 0 / 0 | 0 / 0 | 0 / 0 |
| `callback.rs:38 function` | 11 / 11 | 0 / 0 | 2 / 2 | 1 / 1 |
| `callback.rs:42 get` | 0 / 22 | 0 / 0 | 0 / 4 | 0 / 2 |
| `callback.rs:45 get` | 11 / 11 | 0 / 0 | 2 / 2 | 1 / 1 |
| `callback.rs:45 new_instance` | 11 / 11 | 0 / 0 | 2 / 2 | 1 / 1 |
| `callback.rs:45 set` | 11 / 11 | 0 / 0 | 2 / 2 | 1 / 1 |
| `mcp.rs:100 get` | 6 / 6 | 0 / 0 | 1 / 1 | 7 / 7 |
| `mcp.rs:131 call` | 11 / 11 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp.rs:133 call` | 11 / 11 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp.rs:134 has` | 11 / 11 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp.rs:135 get` | 11 / 11 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp/surface_catalog.rs:197 set` | 7 / 7 | 7 / 7 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:41 set` | 7 / 7 | 7 / 7 | 0 / 0 | 0 / 0 |
| `host_helpers/integration.rs:33 get` | 4 / 8 | 2 / 4 | 0 / 0 | 2 / 4 |
| `host_helpers/integration.rs:95 get` | 0 / 12 | 0 / 6 | 0 / 0 | 0 / 6 |
| `mcp.rs:119 call` | 8 / 8 | 1 / 1 | 0 / 0 | 3 / 3 |
| `mcp/connection.rs:129 set` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:335 set` | 8 / 8 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp/connection.rs:81 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:232 call` | 4 / 4 | 4 / 4 | 0 / 0 | 4 / 4 |
| `mcp/surface_catalog.rs:232 get` | 2 / 6 | 2 / 6 | 0 / 0 | 2 / 6 |
| `mcp/surface_tools.rs:11 get` | 5 / 5 | 4 / 4 | 0 / 0 | 2 / 2 |
| `binding.rs:207 call` | 2 / 2 | 0 / 0 | 0 / 0 | 8 / 8 |
| `callback.rs:27 get` | 0 / 9 | 0 / 6 | 0 / 0 | 0 / 5 |
| `mcp/connection.rs:34 set` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:18 set` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:55 call` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:55 get` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:73 get` | 3 / 6 | 1 / 2 | 0 / 0 | 2 / 4 |
| `host_helpers/integration.rs:33 call` | 4 / 4 | 2 / 2 | 0 / 0 | 2 / 2 |
| `mcp.rs:96 set` | 3 / 3 | 0 / 0 | 0 / 0 | 5 / 5 |
| `mcp/connection.rs:48 set` | 8 / 8 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:196 call` | 4 / 4 | 2 / 2 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:198 call` | 4 / 4 | 2 / 2 | 0 / 0 | 1 / 1 |
| `mcp_server/calls/support.rs:46 get` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:49 get` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:62 set` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:195 set` | 3 / 3 | 1 / 1 | 1 / 1 | 1 / 1 |
| `mcp.rs:38 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:43 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:44 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp/connection.rs:164 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:235 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:84 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:73 call` | 3 / 3 | 1 / 1 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:74 call` | 3 / 3 | 1 / 1 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:75 get` | 3 / 3 | 1 / 1 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:77 get` | 3 / 3 | 1 / 1 | 0 / 0 | 2 / 2 |
| `promise.rs:88 function` | 1 / 1 | 0 / 0 | 0 / 0 | 5 / 5 |
| `binding.rs:207 get` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 8 |
| `executor/dispatch.rs:61 get` | 1 / 1 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:61 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:62 get` | 1 / 1 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:86 get` | 1 / 1 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp.rs:104 get` | 3 / 3 | 0 / 0 | 1 / 1 | 1 / 1 |
| `mcp.rs:148 call` | 3 / 3 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp.rs:50 call` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:84 call` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:84 get` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp/close.rs:82 set` | 0 / 0 | 0 / 0 | 0 / 0 | 5 / 5 |
| `rust/wasm/src/js_glue.rs:80 call` | 0 / 7 | 0 / 2 | 0 / 1 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:80 get` | 0 / 7 | 0 / 2 | 0 / 1 | 0 / 0 |
| `executor/effects.rs:90 get` | 1 / 2 | 0 / 0 | 0 / 0 | 2 / 4 |
| `binding.rs:189 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `binding.rs:189 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `binding.rs:202 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `binding.rs:202 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `binding.rs:216 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `callback.rs:15 function` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/effects.rs:172 get` | 1 / 1 | 0 / 0 | 0 / 0 | 3 / 3 |
| `executor/effects.rs:177 call` | 1 / 1 | 0 / 0 | 0 / 0 | 3 / 3 |
| `host_helpers.rs:26 get` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers.rs:27 get` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers.rs:28 get` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:129 function` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:135 call` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:136 set` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:27 set` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:46 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:73 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:73 new_instance` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:78 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:79 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:80 function` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:84 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:85 call` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/operation_host.rs:94 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/startup.rs:98 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:217 call` | 2 / 2 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:217 get` | 1 / 3 | 0 / 0 | 0 / 0 | 1 / 3 |
| `mcp/surface.rs:23 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:274 call` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp/surface.rs:95 call` | 2 / 2 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:192 set` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:42 get` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:77 call` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:82 get` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:89 set` | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:112 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:112 get` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:140 set` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise/deadline.rs:18 function` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `promise/deadline.rs:29 observe_promise` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `promise/deadline.rs:36 get` | 2 / 2 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp/connection.rs:196 get` | 0 / 4 | 0 / 2 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:198 get` | 0 / 4 | 0 / 2 | 0 / 0 | 0 / 1 |
| `executor/effects.rs:90 call` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/close.rs:55 set` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `mcp/connection.rs:135 call` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:356 set` | 2 / 2 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:357 get` | 2 / 2 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:46 get` | 1 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:63 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:173 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:15 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:105 call` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:112 call` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:113 call` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:142 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:23 get` | 1 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:274 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 5 |
| `mcp/surface.rs:56 get` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:74 get` | 0 / 3 | 0 / 1 | 0 / 0 | 0 / 2 |
| `mcp/surface_catalog.rs:212 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:227 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:229 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:233 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:233 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:235 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:236 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:237 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:26 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:39 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:11 get` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:148 get` | 0 / 3 | 0 / 1 | 0 / 1 | 0 / 0 |
| `mcp.rs:50 get` | 0 / 1 | 0 / 1 | 0 / 1 | 0 / 2 |
| `mcp/startup/generation.rs:98 get` | 2 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:216 get` | 0 / 2 | 0 / 1 | 0 / 1 | 0 / 0 |
| `executor.rs:113 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:152 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:154 function` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:299 has` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:309 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:310 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:65 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:79 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:80 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:81 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:82 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/effects.rs:177 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 3 |
| `executor/owned.rs:64 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:135 get` | 0 / 2 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:171 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:182 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:182 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:256 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:351 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:78 get` | 0 / 2 | 0 / 1 | 0 / 1 | 0 / 0 |
| `mcp/operation_host.rs:84 get` | 0 / 2 | 0 / 1 | 0 / 1 | 0 / 0 |
| `mcp/operations.rs:201 get` | 0 / 0 | 0 / 0 | 2 / 2 | 0 / 0 |
| `mcp/operations.rs:28 set` | 0 / 0 | 0 / 0 | 2 / 2 | 0 / 0 |
| `mcp/startup.rs:24 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:39 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:98 get` | 0 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:101 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:14 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:155 call` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:177 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:5 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:9 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:96 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:142 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:216 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:223 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:224 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:227 function` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:230 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:259 set` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:308 call` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:308 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 3 |
| `mcp/surface.rs:95 get` | 0 / 2 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/surface_catalog.rs:103 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:106 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:107 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:110 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:112 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:117 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:119 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:133 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:135 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:138 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:142 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:15 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:17 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:177 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:190 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:191 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:198 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:199 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:200 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:201 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:204 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:217 call` | 0 / 0 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:219 set` | 0 / 0 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:26 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:29 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:31 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:34 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:35 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:35 function` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:36 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:43 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:47 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:49 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:50 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:55 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:57 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:77 get` | 0 / 2 | 0 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:83 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:87 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:90 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:98 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:26 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:39 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:40 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:56 function` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:60 function` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:64 function` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:171 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:176 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:31 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:207 function` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/owned.rs:192 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `host_effects/timers.rs:25 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `mcp/connection.rs:108 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:135 get` | 0 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operations.rs:204 get` | 0 / 0 | 0 / 0 | 1 / 2 | 0 / 0 |
| `mcp/startup/generation.rs:128 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:105 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:112 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:113 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:318 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `mcp_server/calls/support.rs:77 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:130 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:26 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:18 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:303 call` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 1 |
| `executor/dispatch.rs:43 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/effects.rs:144 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:65 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:77 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:81 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/owned.rs:192 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:25 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:30 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:31 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:44 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:47 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:55 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp.rs:47 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:56 get` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp.rs:57 get` | 0 / 0 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp.rs:60 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp.rs:88 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:101 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:108 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:113 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:114 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:34 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:72 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:72 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:78 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:10 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:108 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:143 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:143 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:15 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:185 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:19 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:19 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:20 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:21 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:22 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:22 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:23 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:239 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:253 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:255 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:257 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:259 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:262 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:263 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:29 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:352 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:352 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:5 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:52 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:55 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:55 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:6 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:64 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:67 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:71 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:79 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:8 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operations.rs:199 set` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/operations.rs:202 call` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/operations.rs:202 get` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/operations.rs:204 call` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/operations.rs:205 call` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp/startup.rs:100 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:11 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:12 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:157 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:172 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:179 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:180 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:181 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:183 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:188 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:191 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:192 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:194 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:195 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:25 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:29 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:44 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:78 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:78 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:102 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:107 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:112 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:128 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:129 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:13 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:130 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:141 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:148 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:155 get` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:164 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:17 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:18 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:20 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:20 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:21 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:4 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:6 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:98 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:201 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:216 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:252 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:253 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:257 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:261 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:262 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:269 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:269 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:270 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:272 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:275 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:276 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:301 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:301 new_instance` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:305 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:307 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:312 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:316 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:318 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:319 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:335 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:336 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:337 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:339 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:341 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:342 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:39 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:54 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:55 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:58 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:59 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:177 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:34 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:35 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:90 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:40 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:17 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:17 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:19 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:68 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:77 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:118 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:128 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:130 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:135 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:135 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:136 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:137 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:138 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:172 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:173 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:175 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:177 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:181 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:181 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:26 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:105 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:12 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:125 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:126 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:158 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:18 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:42 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:48 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:69 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:8 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:188 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/dispatch.rs:43 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `executor/effects.rs:144 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `host_effects/timers.rs:44 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp.rs:47 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:88 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/close.rs:101 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/close.rs:34 call` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:185 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:262 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operations.rs:205 get` | 0 / 0 | 0 / 0 | 0 / 1 | 0 / 0 |
| `mcp/startup.rs:157 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:180 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/startup.rs:191 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:192 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:194 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:195 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:29 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:129 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:141 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:275 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:316 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:335 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:336 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:54 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:68 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:12 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |

## arch3

### Total

| Workload | TS | Native | TS/native | WASM | TS/WASM |
|---|---:|---:|---:|---:|---:|
| mcp-catalog-calls/12 | 3.749 [2.937–4.468] | 3.956 [2.950–4.585] | 0.95× | 4.493 [3.809–5.371] | 0.83× |
| mcp-catalog-calls-cold/12 | 3.110 [3.010–3.662] | 3.259 [3.202–3.828] | 0.95× | 3.750 [3.330–4.386] | 0.83× |
| mcp-catalog-calls/160 | 13.854 [13.854–18.752] | 15.752 [15.075–24.047] | 0.88× | 17.657 [17.202–24.291] | 0.78× |
| mcp-catalog-calls-cold/160 | 13.100 [10.772–16.125] | 12.836 [10.741–15.618] | 1.02× | 14.949 [10.837–15.414] | 0.88× |

### SDK residual

| Workload | TS | Native | TS/native | WASM | TS/WASM |
|---|---:|---:|---:|---:|---:|
| mcp-catalog-calls/12 | 2.184 [1.888–2.653] | 2.479 [2.006–2.857] | 0.88× | 3.088 [2.773–3.408] | 0.71× |
| mcp-catalog-calls-cold/12 | 1.948 [1.874–2.321] | 2.251 [2.225–2.434] | 0.87× | 2.788 [2.455–3.154] | 0.70× |
| mcp-catalog-calls/160 | 9.530 [9.343–12.992] | 11.106 [10.740–16.080] | 0.86× | 13.151 [12.602–18.388] | 0.72× |
| mcp-catalog-calls-cold/160 | 9.415 [7.285–11.226] | 9.977 [7.511–11.419] | 0.94× | 10.014 [7.848–11.010] | 0.94× |

### mcp-catalog-calls-cold/12

An instrumented debug iteration counts Js trait calls. Each cell is native / WASM. Open and close include the server and fixture registration. Calls includes both sides of the transport. The result is checked across both releases and TS. Locations are relative to rust/core/src/js_glue.

| Location | Open | Refresh | Calls | Close |
|---|---:|---:|---:|---:|
| **Total** | 1327 / 1569 | 90 / 108 | 28 / 39 | 356 / 427 |
| `mcp.rs` | 183 / 216 | 24 / 27 | 14 / 16 | 55 / 61 |
| `mcp_server/surface.rs` | 249 / 287 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs` | 222 / 272 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs` | 182 / 216 | 4 / 8 | 0 / 0 | 11 / 13 |
| `mcp/surface.rs` | 102 / 113 | 6 / 7 | 0 / 0 | 57 / 77 |
| `callback.rs` | 78 / 106 | 0 / 0 | 2 / 3 | 16 / 23 |
| `mcp/surface_catalog.rs` | 50 / 55 | 36 / 41 | 0 / 0 | 16 / 20 |
| `promise.rs` | 22 / 22 | 0 / 0 | 0 / 0 | 75 / 75 |
| `host_helpers/integration.rs` | 37 / 46 | 0 / 0 | 0 / 0 | 37 / 46 |
| `mcp_server.rs` | 54 / 54 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs` | 41 / 47 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs` | 18 / 18 | 16 / 16 | 0 / 0 | 2 / 2 |
| `mcp/startup.rs` | 18 / 24 | 0 / 0 | 0 / 0 | 4 / 5 |
| `mcp_server/calls/support.rs` | 24 / 26 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs` | 6 / 7 | 0 / 0 | 0 / 0 | 9 / 17 |
| `mcp/surface_catalog_batch.rs` | 14 / 15 | 4 / 5 | 0 / 0 | 0 / 0 |
| `executor/dispatch.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 17 / 18 |
| `mcp_server/calls/frame.rs` | 0 / 0 | 0 / 0 | 12 / 18 | 0 / 0 |
| `executor/effects.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 11 / 17 |
| `host_helpers.rs` | 7 / 7 | 0 / 0 | 0 / 0 | 7 / 7 |
| `mcp/operation_host.rs` | 12 / 14 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/close.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 11 / 13 |
| `rust/wasm/src/js_glue.rs` | 0 / 16 | 0 / 4 | 0 / 2 | 0 / 1 |
| `executor.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 11 / 11 |
| `host_effects/timers.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 7 / 9 |
| `mcp_server/calls.rs` | 5 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `host_effects.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 5 |
| `executor/owned.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 4 |
| `executor/errors.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `promise/deadline.rs` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |

| Location | Open | Refresh | Calls | Close |
|---|---:|---:|---:|---:|
| **Total** | 1327 / 1569 | 90 / 108 | 28 / 39 | 356 / 427 |
| `mcp.rs:92 get` | 21 / 21 | 6 / 6 | 2 / 2 | 14 / 14 |
| `mcp_server/surface.rs:17 get` | 29 / 29 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:14 get` | 26 / 26 | 0 / 0 | 0 / 0 | 1 / 1 |
| `callback.rs:42 call` | 22 / 22 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp_server/surface.rs:106 set` | 24 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:110 get` | 24 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:117 set` | 24 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:135 function` | 6 / 6 | 0 / 0 | 0 / 0 | 18 / 18 |
| `mcp.rs:76 get` | 12 / 12 | 4 / 4 | 1 / 1 | 4 / 4 |
| `mcp.rs:77 get` | 12 / 12 | 4 / 4 | 1 / 1 | 4 / 4 |
| `mcp/surface.rs:12 get` | 17 / 17 | 2 / 2 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:13 get` | 17 / 17 | 2 / 2 | 0 / 0 | 2 / 2 |
| `mcp/connection.rs:47 set` | 20 / 20 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:119 get` | 8 / 16 | 1 / 2 | 0 / 0 | 3 / 6 |
| `mcp_server.rs:16 get` | 18 / 18 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:22 get` | 18 / 18 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:23 get` | 18 / 18 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:99 get` | 12 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:101 get` | 12 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:96 get` | 12 / 24 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:127 call` | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:127 get` | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:47 call` | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 0 |
| `host_helpers/integration.rs:35 get` | 8 / 8 | 0 / 0 | 0 / 0 | 8 / 8 |
| `mcp.rs:131 get` | 10 / 20 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:133 get` | 10 / 20 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:47 get` | 7 / 23 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:11 get` | 7 / 7 | 6 / 6 | 0 / 0 | 2 / 2 |
| `mcp_server/surface.rs:15 get` | 15 / 15 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:16 get` | 15 / 15 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:100 get` | 6 / 6 | 0 / 0 | 1 / 1 | 7 / 7 |
| `mcp/surface.rs:41 set` | 14 / 14 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:27 call` | 14 / 14 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:27 get` | 14 / 14 | 0 / 0 | 0 / 0 | 0 / 0 |
| `callback.rs:26 function` | 6 / 6 | 0 / 0 | 1 / 1 | 5 / 5 |
| `callback.rs:27 call` | 6 / 6 | 0 / 0 | 1 / 1 | 5 / 5 |
| `callback.rs:38 function` | 11 / 11 | 0 / 0 | 0 / 0 | 1 / 1 |
| `callback.rs:42 get` | 0 / 22 | 0 / 0 | 0 / 0 | 0 / 2 |
| `callback.rs:45 get` | 11 / 11 | 0 / 0 | 0 / 0 | 1 / 1 |
| `callback.rs:45 new_instance` | 11 / 11 | 0 / 0 | 0 / 0 | 1 / 1 |
| `callback.rs:45 set` | 11 / 11 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:94 function` | 6 / 6 | 0 / 0 | 0 / 0 | 6 / 6 |
| `host_helpers/integration.rs:95 call` | 6 / 6 | 0 / 0 | 0 / 0 | 6 / 6 |
| `host_helpers/integration.rs:97 set` | 6 / 6 | 0 / 0 | 0 / 0 | 6 / 6 |
| `mcp.rs:119 call` | 8 / 8 | 1 / 1 | 0 / 0 | 3 / 3 |
| `mcp/connection.rs:129 set` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:335 set` | 8 / 8 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp/connection.rs:81 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:165 call` | 4 / 4 | 4 / 4 | 0 / 0 | 4 / 4 |
| `mcp/surface_catalog.rs:165 get` | 2 / 6 | 2 / 6 | 0 / 0 | 2 / 6 |
| `mcp_server/surface.rs:100 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:104 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:104 new_instance` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:105 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:105 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:107 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:95 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:98 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:98 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:99 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:101 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:107 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:109 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:110 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:117 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:79 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:80 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:84 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:96 call` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:124 observe_promise` | 2 / 2 | 0 / 0 | 0 / 0 | 9 / 9 |
| `mcp.rs:131 call` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:133 call` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:134 has` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:135 get` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:34 set` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:55 call` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:55 get` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `binding.rs:207 call` | 0 / 0 | 0 / 0 | 0 / 0 | 8 / 8 |
| `host_helpers.rs:29 get` | 4 / 4 | 0 / 0 | 0 / 0 | 4 / 4 |
| `host_helpers/integration.rs:35 call` | 4 / 4 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp.rs:96 set` | 3 / 3 | 0 / 0 | 0 / 0 | 5 / 5 |
| `mcp/connection.rs:48 set` | 8 / 8 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:20 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:21 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:23 call` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:25 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:26 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:27 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `mcp/connection.rs:196 call` | 4 / 4 | 2 / 2 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:198 call` | 4 / 4 | 2 / 2 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:130 set` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:46 get` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:49 get` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:62 set` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:184 call` | 2 / 2 | 0 / 0 | 0 / 0 | 5 / 5 |
| `callback.rs:27 get` | 0 / 6 | 0 / 0 | 0 / 1 | 0 / 5 |
| `host_helpers/integration.rs:33 get` | 2 / 4 | 0 / 0 | 0 / 0 | 2 / 4 |
| `host_helpers/integration.rs:95 get` | 0 / 6 | 0 / 0 | 0 / 0 | 0 / 6 |
| `mcp.rs:38 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:43 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:44 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp/connection.rs:164 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:235 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:84 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:21 set` | 3 / 3 | 3 / 3 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:49 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:100 get` | 0 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:107 get` | 0 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:80 get` | 0 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:84 get` | 0 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:104 get` | 3 / 3 | 0 / 0 | 1 / 1 | 1 / 1 |
| `mcp.rs:148 call` | 3 / 3 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp.rs:50 call` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:84 call` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:84 get` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `promise.rs:88 function` | 0 / 0 | 0 / 0 | 0 / 0 | 5 / 5 |
| `rust/wasm/src/js_glue.rs:80 call` | 0 / 7 | 0 / 2 | 0 / 1 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:80 get` | 0 / 7 | 0 / 2 | 0 / 1 | 0 / 0 |
| `mcp/surface.rs:73 get` | 1 / 2 | 0 / 0 | 0 / 0 | 2 / 4 |
| `mcp_server/calls/frame.rs:36 get` | 0 / 0 | 0 / 0 | 3 / 6 | 0 / 0 |
| `binding.rs:207 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 8 |
| `executor/dispatch.rs:61 get` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:61 new_instance` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:62 get` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:86 get` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `host_helpers/integration.rs:33 call` | 2 / 2 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/connection.rs:27 set` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:46 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:9 get` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:23 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:274 call` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp_server/surface.rs:112 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:112 get` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:140 set` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:196 get` | 0 / 4 | 0 / 2 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:198 get` | 0 / 4 | 0 / 2 | 0 / 0 | 0 / 1 |
| `executor/effects.rs:172 get` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `executor/effects.rs:177 call` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `executor/effects.rs:90 get` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 4 |
| `mcp/close.rs:56 set` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `mcp/connection.rs:135 call` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:356 set` | 2 / 2 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:357 get` | 2 / 2 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:46 get` | 1 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:63 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:169 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:15 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:142 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:23 get` | 1 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:274 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 5 |
| `mcp/surface.rs:56 get` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:73 call` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:74 call` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:75 get` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:77 get` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface_catalog.rs:145 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:160 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:162 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:166 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:166 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:168 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:169 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:170 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog_batch.rs:39 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:11 get` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/frame.rs:24 get` | 0 / 0 | 0 / 0 | 3 / 3 | 0 / 0 |
| `mcp_server/calls/frame.rs:33 call` | 0 / 0 | 0 / 0 | 3 / 3 | 0 / 0 |
| `mcp_server/calls/frame.rs:36 call` | 0 / 0 | 0 / 0 | 3 / 3 | 0 / 0 |
| `mcp.rs:148 get` | 0 / 3 | 0 / 1 | 0 / 1 | 0 / 0 |
| `mcp.rs:50 get` | 0 / 1 | 0 / 1 | 0 / 1 | 0 / 2 |
| `mcp/startup/generation.rs:98 get` | 2 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:195 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/effects.rs:90 call` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `host_helpers.rs:26 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers.rs:27 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers.rs:28 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:129 function` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:135 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:136 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:171 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:182 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:182 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:256 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:351 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:25 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:40 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:101 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:14 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:155 call` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:177 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:5 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:9 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:96 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:142 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:217 call` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:217 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 3 |
| `mcp/surface.rs:259 set` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:308 call` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:308 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 3 |
| `mcp/surface.rs:95 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:110 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:124 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:125 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:14 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:150 call` | 0 / 0 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:152 set` | 0 / 0 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:19 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:20 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:30 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:33 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:34 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:37 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:39 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:44 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:46 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:49 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:66 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:68 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:71 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:75 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:26 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:39 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:40 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:171 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:176 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:31 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/effects.rs:177 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 3 |
| `executor/owned.rs:192 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `host_effects/timers.rs:25 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `mcp/connection.rs:108 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:135 get` | 0 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:128 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:318 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `mcp/surface.rs:74 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 2 |
| `mcp_server/calls/frame.rs:33 get` | 0 / 0 | 0 / 0 | 0 / 3 | 0 / 0 |
| `mcp_server/calls/support.rs:77 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:130 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:26 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:18 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:303 call` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 1 |
| `binding.rs:189 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:189 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:202 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:202 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:216 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor.rs:113 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:152 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:154 function` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:299 has` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:309 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:310 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:65 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:79 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:80 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:81 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:82 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/dispatch.rs:43 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/effects.rs:144 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:65 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:77 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:81 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/owned.rs:192 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/owned.rs:64 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects.rs:10 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects.rs:10 new_instance` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects.rs:11 function` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects.rs:28 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:25 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:30 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:31 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:44 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:47 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:55 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:135 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp.rs:40 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:40 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:41 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:47 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:56 get` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp.rs:57 get` | 0 / 0 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp.rs:60 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp.rs:88 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:105 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:110 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:111 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:35 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:73 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:73 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:79 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:96 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:10 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:108 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:143 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:143 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:15 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:185 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:19 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:19 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:21 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:22 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:23 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:23 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:239 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:24 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:253 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:255 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:257 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:259 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:262 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:263 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:29 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:352 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:352 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:5 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:52 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:55 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:55 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:6 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:64 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:67 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:71 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:79 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:8 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:73 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:73 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:78 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:79 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:80 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:84 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:85 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:94 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:12 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:13 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:153 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:168 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:175 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:176 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:177 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:179 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:184 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:187 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:188 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:190 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:191 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:26 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:30 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:102 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:107 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:112 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:128 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:129 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:13 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:130 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:141 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:148 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:155 get` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:164 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:17 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:18 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:20 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:20 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:21 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:4 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:6 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:98 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:105 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:112 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:113 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:201 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:216 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:223 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:224 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:227 function` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:230 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:252 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:253 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:257 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:261 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:262 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:269 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:269 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:270 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:272 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:275 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:276 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:301 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:301 new_instance` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:305 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:307 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:312 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:316 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:318 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:319 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:335 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:336 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:337 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:339 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:341 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:342 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:39 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:54 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:55 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:58 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:59 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:95 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface_catalog.rs:110 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:132 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:133 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:134 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:137 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:52 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:43 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:63 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:67 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:71 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:17 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:17 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:19 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:68 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:77 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:118 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:128 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:130 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:135 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:135 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:136 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:137 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:138 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:172 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:173 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:175 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:177 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:181 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:181 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:26 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:105 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:12 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:125 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:126 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:158 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:18 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:42 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:48 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:69 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:8 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:188 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `promise.rs:207 function` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `promise/deadline.rs:18 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise/deadline.rs:29 observe_promise` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise/deadline.rs:36 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:216 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/dispatch.rs:43 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `executor/effects.rs:144 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `host_effects.rs:28 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `host_effects/timers.rs:44 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp.rs:47 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:88 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/close.rs:35 call` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/close.rs:96 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:185 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:262 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:78 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:84 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:153 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:176 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/startup.rs:187 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:188 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:190 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:191 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:30 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:129 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:141 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:105 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:112 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:113 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:216 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:275 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:316 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:335 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:336 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:54 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:68 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:12 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |

### mcp-catalog-calls-cold/160

An instrumented debug iteration counts Js trait calls. Each cell is native / WASM. Open and close include the server and fixture registration. Calls includes both sides of the transport. The result is checked across both releases and TS. Locations are relative to rust/core/src/js_glue.

| Location | Open | Refresh | Calls | Close |
|---|---:|---:|---:|---:|
| **Total** | 6800 / 8078 | 90 / 108 | 176 / 261 | 352 / 422 |
| `mcp_server/surface_register.rs` | 2738 / 3380 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs` | 2765 / 3247 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs` | 498 / 498 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs` | 180 / 213 | 24 / 27 | 14 / 16 | 55 / 61 |
| `mcp/connection.rs` | 182 / 216 | 4 / 8 | 0 / 0 | 11 / 13 |
| `mcp_server/calls/frame.rs` | 0 / 0 | 0 / 0 | 160 / 240 | 0 / 0 |
| `mcp/surface.rs` | 102 / 113 | 6 / 7 | 0 / 0 | 57 / 77 |
| `callback.rs` | 78 / 106 | 0 / 0 | 2 / 3 | 16 / 23 |
| `mcp/surface_catalog.rs` | 50 / 55 | 36 / 41 | 0 / 0 | 16 / 20 |
| `promise.rs` | 22 / 22 | 0 / 0 | 0 / 0 | 75 / 75 |
| `host_helpers/integration.rs` | 37 / 46 | 0 / 0 | 0 / 0 | 37 / 46 |
| `mcp/startup/generation.rs` | 41 / 47 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs` | 18 / 18 | 16 / 16 | 0 / 0 | 2 / 2 |
| `mcp/startup.rs` | 18 / 24 | 0 / 0 | 0 / 0 | 4 / 5 |
| `mcp_server/calls/support.rs` | 24 / 26 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs` | 6 / 7 | 0 / 0 | 0 / 0 | 9 / 17 |
| `mcp/surface_catalog_batch.rs` | 14 / 15 | 4 / 5 | 0 / 0 | 0 / 0 |
| `executor/dispatch.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 17 / 18 |
| `executor/effects.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 11 / 17 |
| `host_helpers.rs` | 7 / 7 | 0 / 0 | 0 / 0 | 7 / 7 |
| `mcp/operation_host.rs` | 12 / 14 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/close.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 11 / 13 |
| `rust/wasm/src/js_glue.rs` | 0 / 16 | 0 / 4 | 0 / 2 | 0 / 1 |
| `executor.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 11 / 11 |
| `host_effects/timers.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 7 / 9 |
| `mcp_server/calls.rs` | 5 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/owned.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 4 |
| `executor/errors.rs` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `promise/deadline.rs` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |

| Location | Open | Refresh | Calls | Close |
|---|---:|---:|---:|---:|
| **Total** | 6800 / 8078 | 90 / 108 | 176 / 261 | 352 / 422 |
| `mcp_server/surface.rs:17 get` | 325 / 325 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:106 set` | 320 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:110 get` | 320 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:117 set` | 320 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:99 get` | 160 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:101 get` | 160 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:96 get` | 160 / 320 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:16 get` | 166 / 166 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:22 get` | 166 / 166 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server.rs:23 get` | 166 / 166 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:15 get` | 163 / 163 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:16 get` | 163 / 163 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:27 call` | 162 / 162 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:27 get` | 162 / 162 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:100 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:104 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:104 new_instance` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:105 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:105 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:107 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:95 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:98 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:98 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:99 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:101 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:107 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:109 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:110 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:117 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:79 get` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:80 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:84 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:96 call` | 160 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:100 get` | 0 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:107 get` | 0 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:80 get` | 0 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:84 get` | 0 / 160 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/frame.rs:36 get` | 0 / 0 | 0 / 0 | 40 / 80 | 0 / 0 |
| `mcp.rs:92 get` | 21 / 21 | 6 / 6 | 2 / 2 | 14 / 14 |
| `mcp_server/calls/frame.rs:24 get` | 0 / 0 | 0 / 0 | 40 / 40 | 0 / 0 |
| `mcp_server/calls/frame.rs:33 call` | 0 / 0 | 0 / 0 | 40 / 40 | 0 / 0 |
| `mcp_server/calls/frame.rs:36 call` | 0 / 0 | 0 / 0 | 40 / 40 | 0 / 0 |
| `mcp/surface.rs:14 get` | 26 / 26 | 0 / 0 | 0 / 0 | 1 / 1 |
| `callback.rs:42 call` | 22 / 22 | 0 / 0 | 0 / 0 | 2 / 2 |
| `promise.rs:135 function` | 6 / 6 | 0 / 0 | 0 / 0 | 18 / 18 |
| `mcp.rs:76 get` | 12 / 12 | 4 / 4 | 1 / 1 | 4 / 4 |
| `mcp.rs:77 get` | 12 / 12 | 4 / 4 | 1 / 1 | 4 / 4 |
| `mcp/surface.rs:12 get` | 17 / 17 | 2 / 2 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:13 get` | 17 / 17 | 2 / 2 | 0 / 0 | 2 / 2 |
| `mcp/connection.rs:47 set` | 20 / 20 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/frame.rs:33 get` | 0 / 0 | 0 / 0 | 0 / 40 | 0 / 0 |
| `mcp.rs:119 get` | 8 / 16 | 1 / 2 | 0 / 0 | 3 / 6 |
| `mcp.rs:127 call` | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:127 get` | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:47 call` | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 0 |
| `host_helpers/integration.rs:35 get` | 8 / 8 | 0 / 0 | 0 / 0 | 8 / 8 |
| `mcp.rs:131 get` | 10 / 20 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:133 get` | 10 / 20 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:47 get` | 7 / 23 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:11 get` | 7 / 7 | 6 / 6 | 0 / 0 | 2 / 2 |
| `mcp.rs:100 get` | 6 / 6 | 0 / 0 | 1 / 1 | 7 / 7 |
| `mcp/surface.rs:41 set` | 14 / 14 | 0 / 0 | 0 / 0 | 0 / 0 |
| `callback.rs:26 function` | 6 / 6 | 0 / 0 | 1 / 1 | 5 / 5 |
| `callback.rs:27 call` | 6 / 6 | 0 / 0 | 1 / 1 | 5 / 5 |
| `callback.rs:38 function` | 11 / 11 | 0 / 0 | 0 / 0 | 1 / 1 |
| `callback.rs:42 get` | 0 / 22 | 0 / 0 | 0 / 0 | 0 / 2 |
| `callback.rs:45 get` | 11 / 11 | 0 / 0 | 0 / 0 | 1 / 1 |
| `callback.rs:45 new_instance` | 11 / 11 | 0 / 0 | 0 / 0 | 1 / 1 |
| `callback.rs:45 set` | 11 / 11 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:94 function` | 6 / 6 | 0 / 0 | 0 / 0 | 6 / 6 |
| `host_helpers/integration.rs:95 call` | 6 / 6 | 0 / 0 | 0 / 0 | 6 / 6 |
| `host_helpers/integration.rs:97 set` | 6 / 6 | 0 / 0 | 0 / 0 | 6 / 6 |
| `mcp.rs:119 call` | 8 / 8 | 1 / 1 | 0 / 0 | 3 / 3 |
| `mcp/connection.rs:129 set` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:335 set` | 8 / 8 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp/connection.rs:81 get` | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:165 call` | 4 / 4 | 4 / 4 | 0 / 0 | 4 / 4 |
| `mcp/surface_catalog.rs:165 get` | 2 / 6 | 2 / 6 | 0 / 0 | 2 / 6 |
| `promise.rs:124 observe_promise` | 2 / 2 | 0 / 0 | 0 / 0 | 9 / 9 |
| `mcp.rs:131 call` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:133 call` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:134 has` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:135 get` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:34 set` | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:55 call` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:55 get` | 5 / 5 | 5 / 5 | 0 / 0 | 0 / 0 |
| `binding.rs:207 call` | 0 / 0 | 0 / 0 | 0 / 0 | 8 / 8 |
| `host_helpers.rs:29 get` | 4 / 4 | 0 / 0 | 0 / 0 | 4 / 4 |
| `host_helpers/integration.rs:35 call` | 4 / 4 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp.rs:96 set` | 3 / 3 | 0 / 0 | 0 / 0 | 5 / 5 |
| `mcp/connection.rs:48 set` | 8 / 8 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:20 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:21 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:23 call` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:25 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:26 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `promise.rs:27 get` | 2 / 2 | 0 / 0 | 0 / 0 | 6 / 6 |
| `mcp/connection.rs:196 call` | 4 / 4 | 2 / 2 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:198 call` | 4 / 4 | 2 / 2 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:130 set` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:46 get` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:49 get` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:62 set` | 7 / 7 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:184 call` | 2 / 2 | 0 / 0 | 0 / 0 | 5 / 5 |
| `callback.rs:27 get` | 0 / 6 | 0 / 0 | 0 / 1 | 0 / 5 |
| `host_helpers/integration.rs:33 get` | 2 / 4 | 0 / 0 | 0 / 0 | 2 / 4 |
| `host_helpers/integration.rs:95 get` | 0 / 6 | 0 / 0 | 0 / 0 | 0 / 6 |
| `mcp.rs:38 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:43 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:44 get` | 2 / 2 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp/connection.rs:164 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:235 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:84 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:21 set` | 3 / 3 | 3 / 3 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:49 set` | 6 / 6 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:104 get` | 3 / 3 | 0 / 0 | 1 / 1 | 1 / 1 |
| `mcp.rs:148 call` | 3 / 3 | 1 / 1 | 1 / 1 | 0 / 0 |
| `mcp.rs:50 call` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:84 call` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `mcp.rs:84 get` | 1 / 1 | 1 / 1 | 1 / 1 | 2 / 2 |
| `promise.rs:88 function` | 0 / 0 | 0 / 0 | 0 / 0 | 5 / 5 |
| `rust/wasm/src/js_glue.rs:80 call` | 0 / 7 | 0 / 2 | 0 / 1 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:80 get` | 0 / 7 | 0 / 2 | 0 / 1 | 0 / 0 |
| `mcp/surface.rs:73 get` | 1 / 2 | 0 / 0 | 0 / 0 | 2 / 4 |
| `binding.rs:207 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 8 |
| `executor/dispatch.rs:61 get` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:61 new_instance` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:62 get` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `executor/dispatch.rs:86 get` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `host_helpers/integration.rs:33 call` | 2 / 2 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/connection.rs:27 set` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:46 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:9 get` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:23 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:274 call` | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 4 |
| `mcp_server/surface.rs:112 call` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:112 get` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:140 set` | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:196 get` | 0 / 4 | 0 / 2 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:198 get` | 0 / 4 | 0 / 2 | 0 / 0 | 0 / 1 |
| `executor/effects.rs:172 get` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `executor/effects.rs:177 call` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `executor/effects.rs:90 get` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 4 |
| `mcp/close.rs:56 set` | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 3 |
| `mcp/connection.rs:135 call` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:356 set` | 2 / 2 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:357 get` | 2 / 2 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:46 get` | 1 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:63 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:169 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:15 set` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:142 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:23 get` | 1 / 5 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:274 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 5 |
| `mcp/surface.rs:56 get` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:73 call` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:74 call` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:75 get` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:77 get` | 1 / 1 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface_catalog.rs:145 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:160 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:162 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:166 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:166 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:168 set` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:169 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:170 get` | 1 / 1 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog_batch.rs:39 get` | 1 / 2 | 1 / 2 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:11 get` | 3 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:148 get` | 0 / 3 | 0 / 1 | 0 / 1 | 0 / 0 |
| `mcp.rs:50 get` | 0 / 1 | 0 / 1 | 0 / 1 | 0 / 2 |
| `mcp/startup/generation.rs:98 get` | 2 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:195 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/effects.rs:90 call` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `host_helpers.rs:26 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers.rs:27 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers.rs:28 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:129 function` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:135 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:136 set` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:171 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:182 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:182 get` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:256 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:351 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:25 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:40 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:101 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:14 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:155 call` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:177 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:5 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:9 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:96 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:142 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:217 call` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:217 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 3 |
| `mcp/surface.rs:259 set` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:308 call` | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 2 |
| `mcp/surface.rs:308 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 3 |
| `mcp/surface.rs:95 call` | 1 / 1 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:110 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:124 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:125 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:14 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:150 call` | 0 / 0 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:152 set` | 0 / 0 | 1 / 1 | 0 / 0 | 1 / 1 |
| `mcp/surface_catalog.rs:19 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:20 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:30 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:33 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:34 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:37 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:39 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:44 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:46 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:49 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:66 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:68 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:71 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:75 set` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:26 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:39 call` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:40 get` | 1 / 1 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:171 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:176 set` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:31 get` | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/effects.rs:177 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 3 |
| `executor/owned.rs:192 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `host_effects/timers.rs:25 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `mcp/connection.rs:108 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:135 get` | 0 / 3 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:128 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:318 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 2 |
| `mcp/surface.rs:74 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 2 |
| `mcp_server/calls/support.rs:77 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:130 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:26 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:18 get` | 1 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:303 call` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 1 |
| `binding.rs:189 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:189 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:202 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:202 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:216 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor.rs:113 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:152 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:154 function` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:299 has` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:309 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:310 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:65 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:79 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:80 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:81 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor.rs:82 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/dispatch.rs:43 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/effects.rs:144 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:65 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:77 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/errors.rs:81 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/owned.rs:192 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `executor/owned.rs:64 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:25 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:30 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:31 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:44 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:47 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_effects/timers.rs:55 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `host_helpers/integration.rs:135 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp.rs:47 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:56 get` | 0 / 0 | 0 / 0 | 1 / 1 | 0 / 0 |
| `mcp.rs:57 get` | 0 / 0 | 1 / 1 | 0 / 0 | 0 / 0 |
| `mcp.rs:60 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp.rs:88 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:105 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:110 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:111 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:35 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:73 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:73 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:79 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/close.rs:96 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/connection.rs:10 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:108 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:143 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:143 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:15 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:185 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:19 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:19 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:21 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:22 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:23 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:23 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:239 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:24 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:253 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:255 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:257 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:259 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:262 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:263 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:29 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:352 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:352 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:5 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:52 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:55 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:55 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:6 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:64 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:67 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:71 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:79 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:8 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:73 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:73 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:78 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:79 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:80 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:84 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:85 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:94 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:12 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:13 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:153 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:168 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:175 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:176 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:177 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:179 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/startup.rs:184 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:187 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:188 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:190 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:191 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:26 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:30 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:102 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:107 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:112 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:128 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:129 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:13 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:130 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:141 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:148 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:155 get` | 0 / 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:164 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:17 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:18 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:20 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:20 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:21 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:4 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:6 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:98 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:105 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:112 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:113 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:201 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:216 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:223 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:224 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:227 function` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:230 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:252 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:253 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:257 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:261 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:262 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:269 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:269 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:270 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:272 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:275 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:276 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:301 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:301 new_instance` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:305 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:307 get` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:312 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:316 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:318 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:319 set` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `mcp/surface.rs:335 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:336 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:337 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:339 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:341 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:342 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:39 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:54 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:55 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:58 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:59 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:95 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface_catalog.rs:110 get` | 0 / 1 | 0 / 1 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:123 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:132 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:133 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:134 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:137 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog.rs:52 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:43 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:63 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:67 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_catalog_batch.rs:71 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface_tools.rs:17 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:17 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls.rs:19 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:68 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:77 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:118 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:128 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:130 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:131 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:135 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:135 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:136 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:137 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:138 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:172 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:173 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:175 set` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:177 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:181 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:181 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface.rs:26 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:105 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:12 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:125 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:126 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:158 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:18 call` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:42 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:48 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:69 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:7 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:8 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise.rs:188 call` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `promise.rs:207 function` | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 1 |
| `promise/deadline.rs:18 function` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise/deadline.rs:29 observe_promise` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `promise/deadline.rs:36 get` | 1 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `binding.rs:216 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `executor/dispatch.rs:43 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `executor/effects.rs:144 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `host_effects/timers.rs:44 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp.rs:47 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp.rs:88 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/close.rs:35 call` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/close.rs:96 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/connection.rs:185 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/connection.rs:262 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:78 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/operation_host.rs:84 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:153 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:176 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/startup.rs:187 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:188 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:190 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:191 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup.rs:30 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:129 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/startup/generation.rs:141 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:105 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:112 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:113 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:216 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:275 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:316 get` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 1 |
| `mcp/surface.rs:335 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:336 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp/surface.rs:54 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/calls/support.rs:68 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |
| `mcp_server/surface_register.rs:12 get` | 0 / 1 | 0 / 0 | 0 / 0 | 0 / 0 |

## Cold 12-tool repeat

TS wall time doubled between the two full P3 windows. To separate machine load from a change in code, the original benchmark ran again for the cold 12-tool row alone. A second diagnostic added one timestamp after the names read and kept all peer and output checks. Each experiment uses three fresh processes per lane with 46 warmups followed by 181 checked samples per process. Cells show the median of process medians in ms [range]. Phase medians do not add.

| Measurement | TS | Native | TS/native | WASM | TS/WASM |
|---|---:|---:|---:|---:|---:|
| Unmodified P3 total | 1.8694 [1.8541–2.0155] | 1.9906 [1.9731–2.2236] | 0.94× | 2.3527 [2.2572–2.5428] | 0.79× |
| Unmodified P3 residual | 1.1880 [1.1850–1.3124] | 1.4585 [1.4364–1.6310] | 0.81× | 1.8110 [1.7371–1.9072] | 0.66× |
| Refresh + names | 0.7260 [0.6694–0.7617] | 0.7760 [0.7677–0.8627] | 0.94× | 0.9129 [0.9041–0.9405] | 0.80× |
| Three calls | 1.2877 [1.1952–1.4326] | 1.1984 [1.1784–1.4640] | 1.07× | 1.7225 [1.5894–1.7244] | 0.75× |
| Timestamped total | 2.0446 [1.8965–2.2112] | 1.9858 [1.9214–2.3244] | 1.03× | 2.6142 [2.5629–2.6737] | 0.78× |

The timestamped calls include both endpoints. The cold 12-tool debug trace contains one mcpJsBridge, six sdkJsGlue frame entries, four preparedToolDispatch and three jsonGraph entries in this interval. The 160-tool case still pays per server result. The counts identify the work that remains, without attributing every microsecond of wall time to the bridge.
