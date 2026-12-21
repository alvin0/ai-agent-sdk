# M2 attempt 2 · provider attribution

## Parent

The worktree at `bf2039ea` has the same production sources as the accepted attempt-one snapshot `3edb07dd`. I reused the optimized release native and wasm-release core and protocol carriers archived from that build. This is an offline, whole-property profile in a granted quiet window. PR0 invokes the original assertions with a scripted transport. P23 covers 201 logical requests and 416 model sends across 100 seeds. P41 message exercises 98 pairs of reference and Copilot requests, 196 sends in total. Costs below divide by **logical requests**, including each request’s share of setup and test overhead. Exchange calls are separate from model dispatches.

I took user-cycle samples with `perf record -e cycles:u -F 997 --call-graph dwarf,8192` and Node `--perf-basic-prof`. I aligned the monotonic body marks approximately to the perf clock using the process end and the sustained addon samples. A sample is inclusive of the entire process, including concurrent V8 threads. The WASM runs used `--cpu-prof --cpu-prof-interval=200` with body marks, time deltas and function IDs resolved from wasm-bindgen import stacks. The two profilers measure different quantities. Neither is used for the acceptance comparison.

| Case | Addon self | Other code with addon on stack | Recognizable GC outside addon | Other | Total user-cycle samples |
|---|---:|---:|---:|---:|---:|
| P23 | 346 | 459 | 58 | 601 | 1,464 |
| P41 | 208 | 283 | 40 | 365 | 896 |

The P23 classified stacks account for 805/1,464 samples (55%). P41 has 491/896 (55%). This includes host calls under Rust, e.g. V8 executing a callback, as well as actual native compute. It excludes JS that resumed with no Rust frame. The old [Batch 34](wire-b34-time.md) attribution cannot be carried over as an absolute estimate. The whole parent P23 CPU median was 11.48 ms/seed vs TS 3.23, a gap of 8.25 ms, already smaller than the old 13.8 ms. Applying the sample share illustratively to the entire native thread CPU median gives 6.31 ms/seed inside or below the addon. This supports boundary and glue as a major cost but does not isolate a causal cost per N-API call.

## Phase estimates

The first recognizable provider frame from the leaf owns a sample. Preparation includes construction, configuration, endpoint setup, catalog, credential and related callback work. Response head includes error normalization. The driver is a fallback for unsplit promises, bridge, timer and iterator infrastructure. Other includes fixture, runtime, GC, idle and incomplete stacks. A zero or small count is not proof that a phase did no work.

Separate uprobe counts from `napi-count` subtract a load-only run. The DWARF uprobe trace lost 27.17% of P23 and 13.66% of P41 samples. I used the retained stacks subsampled during extraction (25,347 and 16,491 within the approximate windows) for shares only. WASM counts wrap each imported function during the body and take one stack per 137 imports in a separate run. Estimates scale the independently counted totals by phase share. This does not correct for biased stack loss.

| Case | Phase | Native samples | N-API/request ≈ | WASM profile µs/request | Imports/request ≈ |
|---|---|---:|---:|---:|---:|
| P23 | prepare | 271 | 2247.1 | 2459.0 | 2152.0 |
| P23 | admit | 87 | 724.1 | 798.5 | 646.9 |
| P23 | encode | 73 | 49.9 | 541.5 | 47.7 |
| P23 | fetch | 47 | 183.7 | 504.6 | 123.4 |
| P23 | head | 18 | 209.7 | 303.6 | 411.0 |
| P23 | stream | 40 | 308.8 | 417.7 | 239.3 |
| P23 | publish | 113 | 697.8 | 944.4 | 632.6 |
| P23 | usage | 41 | 32.1 | 30.7 | 28.6 |
| P23 | retry | 43 | 353.1 | 246.4 | 269.9 |
| P23 | driver | 304 | 926.3 | 604.6 | 578.7 |
| P23 | other | 427 | 725.1 | 1329.1 | 165.0 |
| **P23** | **total** | 1464 | 6457.7 | 8180.0 | 5295.1 |
| P41 | prepare | 204 | 1460.2 | 2230.7 | 1503.1 |
| P41 | admit | 51 | 369.6 | 662.0 | 313.2 |
| P41 | encode | 50 | 43.7 | 498.9 | 51.7 |
| P41 | fetch | 23 | 137.7 | 471.3 | 192.3 |
| P41 | head | 25 | 197.8 | 337.7 | 440.4 |
| P41 | stream | 14 | 87.0 | 232.1 | 51.0 |
| P41 | publish | 38 | 146.7 | 500.8 | 116.1 |
| P41 | usage | 24 | 108.2 | 129.1 | 90.9 |
| P41 | retry | 22 | 53.1 | 95.6 | 43.3 |
| P41 | driver | 179 | 576.6 | 327.7 | 251.7 |
| P41 | other | 266 | 423.8 | 744.6 | 65.0 |
| **P41** | **total** | 896 | 3604.3 | 6230.4 | 3118.7 |

Admit covers capture, limits, validation and stream admission. Fetch covers dispatch, stream covers SSE reads and decoding, publish covers event delivery, usage includes terminal accounting and observation, and retry includes backoff. The largest identifiable call sites include credential preparation, adapter dispatch, operation startup, promise reactions, channel sends, body reads and private stop-error construction. The first two rows below count direct N-API creation calls only, excluding objects allocated by JS, constructors, parsing or V8 internally.

| Parent | Plain object/request | Array/request | Function/request | Promise/request |
|---|---:|---:|---:|---:|
| P23 | 124.0 | 26.2 | 98.3 | 29.8 |
| P41 | 80.3 | 21.5 | 61.3 | 11.0 |

## Attempt two · transfer counts

Native totals use the same uprobe set, subtracting 1,235 startup calls from each process. The WASM proxy counts imports while the assertions run. Direct object creations use the same load subtraction. The entries in the second table are public binding method calls, a different unit. Neither measure includes ordinary JS calls made wholly inside the host.

| Case per request | N-API | WASM imports | Objects | Arrays | Functions | Promises |
|---|---:|---:|---:|---:|---:|---:|
| P23 | 6457.7 → 5985.2 | 5295.1 → 4718.4 | 124.0 → 114.5 | 26.2 → 24.1 | 98.3 → 96.2 | 29.8 → 29.8 |
| P41 | 3604.3 → 3443.7 | 3118.7 → 2803.7 | 80.3 → 75.6 | 21.5 → 20.0 | 61.3 → 60.3 | 11.0 → 11.0 |

The cold trace also sees five one-off initialization entries per property excluded from the PR0 rows. Grouping by the exported method gives the following entries per logical request on both releases. Counts shared by both backends appear once. The WASM-only row is additive.

| Export group | P23 | P41 |
|---|---:|---:|
| Preparation and construction | 11.965 | 17.015 |
| Retry policy and wrapper | 1.995 | 2.000 |
| Shared HTTP and stream drivers | 4.134 | 3.500 |
| WASM task ownership transfer | 1.567 | 1.000 |
| Admission and messages | 3.000 | 3.000 |
| Codecs | 1.000 | 1.000 |
| Chat stream operations | 0.965 | 0.250 |
| Error construction | 2.139 | 2.000 |
| Observation | 0.000 | 4.000 |

Preparation includes credential operations, entropy and setup. The HTTP driver may cover fetch, headers, read, publish and terminal work in one invocation. Counting a binding entry in every covered phase would inflate the total. Use the stack estimates above for work inside a call. The reduction is inside the bindings. Even after this change P23 still creates almost a hundred native functions per logical request.
