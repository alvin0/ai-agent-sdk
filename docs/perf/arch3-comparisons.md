# Session and effects comparisons

P1 uses Node 24 and the built public SDK with the offline adapter. Each cell is the median time per invocation in ms [Q1–Q3] across 45 samples (three rotations of 15), after at least 90 warmups. TS is the 65bdc1d comparison run with the final session and effects changes. I10 is the earlier integration 10 gate at 32683229. The two gates ran separately. Use the adjacent comparison below to assess changes. All 11 output digests match across both gates and all three lanes. No finalizer yields or forced collections were inserted.

| Workload | TS | I10 native | New native | TS/new | I10 WASM | New WASM | TS/new |
|---|---:|---:|---:|---:|---:|---:|---:|
| agent-3x4 | 28.6152 [22.5326–31.3911] | 5.3065 [5.1447–5.7756] | 8.6994 [7.9600–9.2076] | 3.29× | 6.2039 [5.9317–6.8064] | 10.2686 [8.5528–11.2959] | 2.79× |
| agent-stream-3x4 | 32.8365 [29.1666–35.9546] | 7.4390 [7.0172–8.2519] | 12.0970 [10.6448–12.8430] | 2.71× | 7.8300 [7.5273–8.2092] | 11.9540 [10.0902–12.7413] | 2.75× |
| agent-8x12 | 170.4336 [151.5741–180.4293] | 26.8843 [25.5687–29.1771] | 42.8398 [39.3761–47.8129] | 3.98× | 24.9921 [24.1011–26.6689] | 33.2159 [30.9246–36.5920] | 5.13× |
| history-128 | 0.0219 [0.0197–0.0296] | 0.0177 [0.0163–0.0186] | 0.0197 [0.0182–0.0277] | 1.11× | 0.0173 [0.0168–0.0231] | 0.0222 [0.0177–0.0294] | 0.98× |
| history-4096 | 5.2175 [5.0584–5.7322] | 0.4916 [0.3251–0.5222] | 0.5625 [0.5281–0.6382] | 9.28× | 0.3633 [0.3135–0.3796] | 0.4869 [0.3706–0.6696] | 10.72× |
| schema-16 | 0.0281 [0.0261–0.0336] | 0.0229 [0.0190–0.0237] | 0.0261 [0.0243–0.0293] | 1.07× | 0.0232 [0.0224–0.0242] | 0.0244 [0.0236–0.0287] | 1.15× |
| schema-768 | 0.4773 [0.4567–0.5722] | 0.4239 [0.3527–0.4407] | 0.4626 [0.4457–0.5142] | 1.03× | 0.4254 [0.4181–0.4396] | 0.4528 [0.4442–0.5562] | 1.05× |
| team-3 | 21.4719 [18.2986–24.8955] | 5.3254 [5.1627–5.7617] | 7.4830 [6.9492–8.1833] | 2.87× | 5.7094 [5.6043–6.5978] | 8.8897 [7.9177–9.9109] | 2.42× |
| team-3-factory | 23.4326 [21.0289–27.3393] | 5.6666 [5.3455–6.2440] | 8.4566 [7.3665–9.1814] | 2.77× | 5.7329 [5.4227–6.2446] | 8.3822 [7.7630–9.2463] | 2.80× |
| program-4 | 8.5693 [7.5505–9.4616] | 4.0705 [3.9448–4.4965] | 6.4123 [5.8548–6.8182] | 1.34× | 4.4831 [4.3004–4.9008] | 6.7023 [6.3098–7.5865] | 1.28× |
| team-12 | 67.1895 [57.2147–76.0848] | 9.7409 [9.2764–10.1451] | 14.6237 [13.0592–16.8482] | 4.59× | 10.1518 [9.7667–10.4763] | 13.9480 [12.7843–14.9891] | 4.82× |

## Adjacent release pairs

Twelve processes per backend, each with 120 warmups and 48 pairs, alternating load order. The table shows median percent change in elapsed time [95% process bootstrap interval, 4,096 resamples]. A negative change means less time. Both releases must agree with the TS output digest.

| Workload | Native | WASM |
|---|---:|---:|
| agent-stream-3x4 | -0.25% [-1.31, 1.19] | -0.55% [-1.57, 0.72] |
| program-4 | 0.15% [-1.00, 0.99] | 0.76% [0.17, 2.53] |
| team-3 | 0.04% [-0.74, 0.88] | -1.51% [-2.83, -0.08] |

### Adjacent run

Median ms [Q1–Q3] and paired percent change [Q1–Q3].

| Workload | I10 native | New native | Change | I10 WASM | New WASM | Change |
|---|---:|---:|---:|---:|---:|---:|
| agent-stream-3x4 | 8.4820 [6.9214–9.5545] | 8.4680 [7.0291–9.4669] | +0.7% [-7.6, +12.1] | 8.7188 [7.7372–9.9373] | 8.7142 [7.6746–9.9027] | -0.5% [-11.2, +10.7] |
| program-4 | 3.2958 [2.9161–3.7648] | 3.3044 [2.9419–3.7929] | +0.3% [-8.7, +10.1] | 3.6820 [3.2101–4.2024] | 3.7141 [3.2054–4.1563] | +2.1% [-7.9, +11.5] |
| team-3 | 5.4003 [4.8844–6.1305] | 5.5037 [4.9680–6.0926] | +0.7% [-9.2, +12.0] | 5.7622 [5.0455–6.8050] | 5.7328 [4.9517–6.6886] | -2.0% [-12.4, +11.2] |

### Repeat run

Median ms [Q1–Q3] and paired percent change [Q1–Q3].

| Workload | I10 native | New native | Change | I10 WASM | New WASM | Change |
|---|---:|---:|---:|---:|---:|---:|
| agent-stream-3x4 | 8.4155 [7.7341–9.5448] | 8.4395 [7.5805–9.5574] | -0.7% [-11.1, +8.9] | 8.3299 [7.6270–9.4436] | 8.4595 [7.7103–9.7606] | -0.6% [-9.6, +11.6] |
| program-4 | 3.1056 [2.8685–3.4982] | 3.0946 [2.7934–3.5541] | +0.1% [-7.8, +7.3] | 3.6493 [3.3813–4.5050] | 3.6929 [3.3197–4.4547] | +0.3% [-7.4, +8.2] |
| team-3 | 5.2145 [4.8207–5.6178] | 5.1088 [4.7670–5.8615] | -0.6% [-8.0, +7.2] | 5.4601 [4.9724–6.1852] | 5.3387 [4.8809–6.2053] | -1.2% [-9.4, +8.2] |

### Program-4 additional pairs

The first 12 processes showed a small WASM increase whose interval excluded zero. Two more independent six-process blocks used the same 120 warmups, 48 pairs and alternating order on each backend. All output checks passed. Pooling all 24 processes per backend gives 1,152 pairs per lane. The pooled median changes and 95% process bootstrap intervals are +0.23% [−0.38%, +1.13%] native and +0.59% [−0.22%, +1.40%] WASM. Neither establishes a change. The original runs are retained above.

| Block | I10 native | New native | Change | I10 WASM | New WASM | Change |
|---|---:|---:|---:|---:|---:|---:|
| Third | 3.4465 [3.1260–3.8911] | 3.4830 [3.1556–4.1875] | +2.8% [-7.0, +11.9] | 4.4117 [3.8199–5.1838] | 4.3262 [3.8351–5.0862] | -0.7% [-13.1, +11.6] |
| Fourth | 3.4080 [3.1031–3.8308] | 3.3790 [3.0855–3.7971] | -0.7% [-7.9, +7.5] | 4.2079 [3.7690–4.9825] | 4.1704 [3.7494–4.9359] | +1.0% [-7.8, +10.6] |
