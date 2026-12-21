# S-e regression checks

The comparison is cumulative against S-d (`d7f2751d`). All measurements used grants for perf-wire. The earlier [progress report](progress.md#s-e--copilot-adapter-and-model-registry-construction) describes the original S-e submission. No request-generation implementation in this correction.

## Isolating the failures

The original crossed experiment found 276.5 → 287.6 µs on the first constructor with the same old carrier, and 473.6 → 497.9 µs on registration with the same old host and changed carrier. A cold construction cannot hit a decoded-packet cache. The correction drops the extra wrapper allocation, still comparing the entire response before reuse. It leaves validation in Rust. On registration the native binding still consumes one exchange packet. The host uses `String.prototype.isWellFormed` when available, retaining the Unicode regex fallback, and builds packet arrays without mapper closures. The key representation still distinguishes isolated surrogates, replacement characters, valid pairs and reserved prefixes. Removing the duplicate reverse index leaves one authoritative topology.

An intermediate build looked up every duplicate candidate in Rust. First native routes reached 0.994 [0.977,1.009] in matched paths but WASM routes rose to 1.062 [1.031,1.127] in the rotating comparison. The first empty store had started calling the WASM getter before the exchange. The final build skips this when there are no capabilities. Nonempty stores now pay a lookup for a duplicate check, including during reentrant callbacks. The registration micro and P1 include the final implementation.

The interleaved WASM store regression reproduced before correction, even though the import count was unchanged. Sampling the clone separately showed cost on both sides of that operation. The clone stays. A module-local frozen template holds only Rust constants and binding methods. The typed host materializer creates the frozen public object and binds a fresh private receiver to those methods. No credential, runner or revision state is shared. Old peers retain the former construction path. Store imports over eight measured constructions fell from 29 to 15, with ten sets, two object creations, two binds and a freeze removed from the individual imports. Native subtraction over 704 constructions gives about 43 → 28 calls. The change removes bridge work directly. It does not prove why clone time was sensitive to the preceding adapter.

## First-constructor cutoff

The combined route probe hid a cost. After the string and packet changes, first registration was 0.932× but first construction still measured 1.066× in three runs of 24 pairs, even with just one runtime selection. The final correction makes the private store a class with shared prototype methods. Each instance has its own Rust topology, JS capability map, optional opaque-key index, sequence and retry reference. This removes the per-construction lookup and encoding closures and the six method allocations. No module warmup, registration deferral or pre-populated routes. The typed store remains internal. Its callers keep the receiver.

Fresh processes using equal-length archived roots, alternating order in each of three runs. The cutoff was ≤1.03 before rounding for the constructor. The pooled interval resamples the 72 paired ratios and the gate is the median of run medians.

| Native phase | Run 1 | Run 2 | Run 3 | Pooled ratio [90%] | Gate |
|---|---:|---:|---:|---:|---:|
| Constructor | 0.974 | 0.984 | 0.962 | 0.970 [0.956,0.986] | 0.974 |
| Registration | 0.958 | 0.954 | 0.952 | 0.954 [0.943,0.963] | 0.954 |
| Combined | 0.962 | 0.966 | 0.958 | 0.962 [0.951,0.971] | 0.962 |

## Rotating comparison

Ten rounds, alternating parent/candidate order, fresh processes. Absolute columns are medians. Ratios use paired medians with 90% bootstrap intervals (10,000 resamples, seed 58). Lower is better. Arch17 setup in µs and PR0 fixture construction probes per seed in µs (wall and thread CPU). Storeonly stops before adapter construction. Store measures the same call interleaved with fresh adapters. P41 message has two construction windows in each of 98 scenarios. P23 and P4 each measure 100.

| Operation | TS | S-d native | Fixed native | S-d WASM | Fixed WASM | N/TS | W/TS | N/S-d | W/S-d |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| storeonly | 4.965 | 10.012 | 7.667 | 18.195 | 11.173 | 1.546 [1.526,1.570] | 2.249 [2.215,2.306] | 0.766 [0.755,0.790] | 0.613 [0.606,0.641] |
| store | 9.172 | 20.485 | 17.740 | 23.793 | 24.175 | 1.939 [1.887,1.973] | 2.555 [2.349,3.323] | 0.862 [0.844,0.880] | 1.011 [0.959,1.160] |
| adapter | 64.318 | 264.990 | 196.355 | 299.436 | 292.653 | 3.055 [2.991,3.104] | 4.573 [3.984,5.366] | 0.742 [0.730,0.744] | 0.986 [0.904,1.055] |
| registry | 0.692 | 4.991 | 2.463 | 5.022 | 2.328 | 3.600 [3.489,3.744] | 3.361 [3.215,3.485] | 0.493 [0.478,0.499] | 0.457 [0.448,0.481] |
| register | 3.791 | 9.121 | 8.896 | 8.997 | 7.493 | 2.331 [2.289,2.457] | 1.983 [1.948,2.069] | 0.958 [0.930,1.005] | 0.839 [0.816,0.950] |
| P23 wall | 194.484 | 556.394 | 445.852 | 544.036 | 430.111 | 2.260 [2.094,2.351] | 2.256 [2.175,2.559] | 0.806 [0.796,0.827] | 0.824 [0.772,0.856] |
| P23 cpu | 177.770 | 568.250 | 495.070 | 609.800 | 435.315 | 2.640 [2.464,3.215] | 2.660 [2.396,2.940] | 0.873 [0.814,0.981] | 0.799 [0.672,0.867] |
| P41 message wall | 249.892 | 994.696 | 896.384 | 1076.737 | 1051.675 | 3.524 [3.180,3.789] | 4.408 [3.892,4.506] | 0.895 [0.888,0.930] | 0.967 [0.906,0.978] |
| P41 message cpu | 262.582 | 1009.964 | 910.684 | 1138.842 | 1055.949 | 3.268 [2.991,4.088] | 4.479 [3.828,4.817] | 0.900 [0.818,0.959] | 0.931 [0.872,0.949] |
| P4 wall | 183.464 | 517.400 | 427.151 | 547.520 | 434.838 | 2.302 [1.972,2.503] | 2.610 [2.347,2.768] | 0.835 [0.835,0.867] | 0.820 [0.795,0.838] |
| P4 cpu | 174.065 | 514.025 | 466.555 | 560.695 | 437.375 | 2.411 [2.219,2.848] | 2.996 [2.620,3.275] | 0.859 [0.773,0.942] | 0.855 [0.739,0.871] |

First process in ms, elapsed excludes import, cold includes it.

| Operation | TS | S-d native | Fixed native | S-d WASM | Fixed WASM | N/TS | W/TS | N/S-d | W/S-d |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| install | 205.448 | 82.406 | 83.593 | 158.211 | 158.177 | 0.414 [0.389,0.436] | 0.758 [0.745,0.784] | 1.014 [0.988,1.071] | 0.989 [0.972,1.017] |
| define | 0.884 | 0.741 | 0.737 | 1.437 | 1.516 | 0.834 [0.816,0.837] | 1.707 [1.607,1.858] | 1.002 [0.991,1.017] | 1.025 [1.008,1.106] |
| routes | 0.534 | 0.778 | 0.770 | 1.610 | 1.562 | 1.423 [1.394,1.491] | 2.888 [2.806,2.990] | 0.974 [0.963,1.022] | 0.970 [0.946,1.017] |
| open | 1.603 | 2.256 | 2.364 | 6.400 | 6.423 | 1.479 [1.420,1.518] | 4.007 [3.880,4.563] | 1.037 [1.002,1.055] | 1.002 [0.997,1.040] |
| run | 21.998 | 7.425 | 7.703 | 31.953 | 31.924 | 0.342 [0.328,0.373] | 1.450 [1.430,1.465] | 1.031 [1.004,1.046] | 0.991 [0.980,1.005] |
| elapsed | 25.259 | 11.751 | 12.052 | 45.064 | 44.898 | 0.470 [0.444,0.511] | 1.778 [1.749,1.804] | 1.020 [1.003,1.039] | 1.002 [0.985,1.026] |
| cold | 233.044 | 94.157 | 95.997 | 203.693 | 204.091 | 0.420 [0.405,0.437] | 0.870 [0.856,0.898] | 1.017 [0.992,1.062] | 0.991 [0.972,1.012] |

## Matched paths

Twelve more alternating pairs. Both builds loaded from equal-length archive roots, including their respective built core, Copilot and carriers. All absolute times in µs. The split native probe samples the clock between constructor and registration, separately from the uninterrupted routes row. Store rows labelled both interleave the adapter.

| Operation | S-d | Fixed | Fixed/S-d [90%] |
|---|---:|---:|---:|
| ctor | 266.38 | 263.13 | 0.982 [0.975,1.051] |
| register | 485.3 | 460.58 | 0.939 [0.930,0.980] |
| both | 749.66 | 725.35 | 0.961 [0.946,1.018] |
| install | 83652.62 | 83976.18 | 1.004 [0.993,1.029] |
| routes | 800.82 | 764.24 | 0.965 [0.912,0.983] |
| open | 2353.81 | 2301.75 | 0.999 [0.943,1.013] |
| run | 7450.6 | 7544.12 | 0.997 [0.940,1.037] |
| elapsed | 11790.41 | 11959.08 | 0.988 [0.931,1.034] |
| cold | 96241.66 | 96905.53 | 1.008 [0.992,1.038] |
| w-install | 160827.99 | 160534.54 | 1.011 [0.932,1.032] |
| w-define | 1430.69 | 1434.45 | 0.995 [0.901,1.101] |
| w-routes | 1645.16 | 1529.86 | 0.938 [0.871,0.973] |
| w-open | 6433.22 | 6384.43 | 0.991 [0.917,1.031] |
| w-elapsed | 45421.9 | 44570.38 | 0.981 [0.960,1.000] |
| w-cold | 206193.39 | 205863.86 | 0.985 [0.945,1.015] |
| native-store | 10.11 | 7.77 | 0.768 [0.748,0.781] |
| native-both | 22.27 | 17.97 | 0.822 [0.777,0.850] |
| wasm-store | 18.72 | 11.08 | 0.602 [0.578,0.616] |
| wasm-both | 23.33 | 21.71 | 0.901 [0.759,0.995] |
| wasm-adapter | 297.64 | 261.11 | 0.874 [0.774,0.933] |

## P1

Median of three run medians on the right, each from 24 adjacent pairs. The pooled median and bootstrap interval use all 72 observations. The runner checked output digests. Native agent-stream-3x4 reached 1.039 on the intermediate build, pooled 1.004 [0.991,1.022]. The complete gate below is on the final build.

| Backend and workload | Run 1 | Run 2 | Run 3 | Pooled ratio [90%] | Gate |
|---|---:|---:|---:|---:|---:|
| native agent-3x4 | 1.015 | 0.964 | 1.001 | 0.993 [0.971,1.011] | 1.001 |
| native agent-stream-3x4 | 1.018 | 0.986 | 1.011 | 1.006 [0.988,1.020] | 1.011 |
| native agent-8x12 | 1.012 | 0.992 | 0.984 | 1.002 [0.968,1.037] | 0.992 |
| native history-128 | 0.978 | 0.980 | 1.038 | 0.988 [0.981,1.012] | 0.980 |
| native history-4096 | 0.935 | 0.942 | 1.065 | 0.966 [0.943,0.986] | 0.942 |
| native schema-16 | 1.008 | 0.995 | 1.003 | 1.002 [0.999,1.005] | 1.003 |
| native schema-768 | 1.000 | 0.999 | 0.998 | 0.999 [0.998,1.001] | 0.999 |
| native team-3 | 1.003 | 0.982 | 1.000 | 0.996 [0.989,1.003] | 1.000 |
| native team-3-factory | 0.991 | 0.994 | 0.997 | 0.994 [0.986,1.001] | 0.994 |
| native program-4 | 1.014 | 0.970 | 1.028 | 1.013 [1.004,1.021] | 1.014 |
| native team-12 | 1.007 | 0.997 | 1.007 | 1.006 [0.996,1.016] | 1.007 |
| wasm agent-3x4 | 0.993 | 0.990 | 0.987 | 0.993 [0.973,1.000] | 0.990 |
| wasm agent-stream-3x4 | 1.014 | 1.001 | 1.008 | 1.004 [0.986,1.019] | 1.008 |
| wasm agent-8x12 | 0.972 | 1.026 | 0.996 | 1.000 [0.980,1.023] | 0.996 |
| wasm history-128 | 1.024 | 0.981 | 1.001 | 1.002 [0.991,1.021] | 1.001 |
| wasm history-4096 | 1.012 | 0.996 | 1.003 | 1.000 [0.988,1.019] | 1.003 |
| wasm schema-16 | 1.002 | 0.997 | 1.001 | 0.998 [0.996,1.003] | 1.001 |
| wasm schema-768 | 1.000 | 1.000 | 1.000 | 1.000 [0.998,1.001] | 1.000 |
| wasm team-3 | 1.026 | 1.008 | 1.009 | 1.017 [0.983,1.037] | 1.009 |
| wasm team-3-factory | 1.008 | 0.982 | 0.996 | 0.996 [0.988,1.006] | 0.996 |
| wasm program-4 | 0.991 | 0.996 | 1.006 | 0.996 [0.986,1.007] | 0.996 |
| wasm team-12 | 1.002 | 1.000 | 0.989 | 0.998 [0.991,1.002] | 1.000 |

## Reading the controls

The rotating comparison showed native open at 1.037 and run at 1.031. The separate 12-pair control gave 0.999 and 0.997, with cold at 1.008. Neither excess replicated. The unchanged native program-4 row was 1.014, pooled 1.013 [1.004,1.021]. It includes registry setup and merits monitoring, although it passed the 1.03 ceiling.

The interleaved WASM store was 1.011 [0.959,1.160] in rotation and 0.901 [0.759,0.995] in the matched control. The WASM adapter was 0.986 [0.904,1.055] in rotation and 0.874 [0.774,0.933] in the matched control. These disagree about gain size. The rotating sample did not reproduce the original 10% WASM adapter gain. The combined P23 construction result is clearer at 0.824 [0.772,0.856]. No claim of TS parity follows from the improvement against S-d.
