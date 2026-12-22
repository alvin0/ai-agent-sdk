# Wire 7

Target history-batch.ts, history-freeze.ts and the remaining run-engine-stream.ts lifecycle. Include the adjacent history-host.ts commit path where it consumes the batches. The request, receipt and port modules are generated and excluded from handwritten core. Keep the history replay packet transport on its existing Rust projection boundary to preserve history-128 throughput.

## Scope and comparison

Reapplied 332a5786 on wire-6d without changing its conversion. ABI 972. On int33f and here, run-engine-compaction.ts has 94 physical lines including imports, interfaces and the adapter for compact receipts. The compaction state machine moved in wire-5. The earlier outstanding list predates that integration.

Rust drives stream delivery and backpressure, first-history graph handling, admission, transfer of a detached seed, measurement windows and publication. An ordered detached-row shape check remains in TypeScript. Reading its fields individually across the native boundary exceeded the large-history audit timeout. The host stops at the first mismatch and Rust resumes validation on that row.

The static key pool stays separate. The bounded dynamic cache stops admitting new names at capacity, preserving warm entries. CROSSINGS_STRESS_NAMES=1 injects 4,096 distinct names between WASM samples. Team-3 and team-12 retain identical import counts and per-entry breakdowns after pressure. The probe resets counters on each side of the injection. Crossing overruns below are advisory.

```
Base: 757a19c6852fde319d1fc1a09de8e64372399f84   Head: 1e37a1aabe5de0b2dccb301b8d386f790450fa3c
Handwritten core TS: 8644 → 8392 (-252)   Files deleted: 0   Files added: 0
Debt (secondary): 2553 → 2342 (-211)
Allowlist added: none   Allowlist removed: none
Changed files: 20   Changed tests: 1
Crossings tool-dispatch: native 750 / WASM 585 (ceiling 1472 / 1002)
Crossings tool-around: native 862 / WASM 676 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18702 / WASM 17858 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 6246 / WASM 5785 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7469 / WASM 8021 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6863 / WASM 7416 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17447 / WASM 16974 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1078 / WASM 1191 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4415 / WASM 4707 (ceiling 7686 / 6588)
```

## Interleaved smoke

Int50 supersedes int33d as the control. Historical results below informed [the approved redesign](wire-7-design.md). The int32y limit is 2×. The script labels values above 1.5× as regressions.

### First combined build against int33d, 51 rounds

```
native agent-3x4 14.5745 → 15.5128 ms/op 1.010x
native team-3 13.6685 → 14.0022 ms/op 1.030x
native program-4 12.3729 → 12.8646 ms/op 1.029x
native tool-dispatch 0.7437 → 0.7563 ms/op 1.000x
native history-128 0.0174 → 0.0170 ms/op 0.991x
native embedMany 5.5429 → 5.3565 ms/op 1.009x
wasm agent-3x4 17.1795 → 17.7891 ms/op 1.076x
wasm team-3 13.5911 → 15.1218 ms/op 1.093x
wasm program-4 9.8817 → 10.8445 ms/op 1.050x
wasm tool-dispatch 0.5599 → 0.5840 ms/op 1.163x
wasm history-128 0.0494 → 0.0543 ms/op 1.218x
wasm embedMany 6.1443 → 6.6957 ms/op 1.117x
```

### Revised graph path against int33d, 101 rounds

```
native agent-3x4 16.8756 → 16.3700 ms/op 0.987x
native team-3 12.4012 → 12.2800 ms/op 0.997x
native program-4 9.3544 → 9.1169 ms/op 1.003x
native tool-dispatch 0.5859 → 0.5498 ms/op 0.965x
native history-128 0.0136 → 0.0144 ms/op 1.024x
native embedMany 5.2540 → 5.3850 ms/op 1.025x
wasm agent-3x4 13.5922 → 14.3569 ms/op 1.077x
wasm team-3 17.1302 → 18.3094 ms/op 1.068x
wasm program-4 12.1302 → 12.7585 ms/op 1.054x
wasm tool-dispatch 0.5526 → 0.6982 ms/op 1.180x
wasm history-128 0.0644 → 0.0603 ms/op 1.059x
wasm embedMany 7.8299 → 8.0259 ms/op 1.055x
```

### Revised graph path against int32y, 101 rounds

```
native agent-3x4 11.3997 → 21.5005 ms/op 1.843x REGRESSION
native team-3 9.5334 → 17.7005 ms/op 1.831x REGRESSION
native program-4 6.4948 → 10.7097 ms/op 1.671x REGRESSION
native tool-dispatch 0.7560 → 0.8297 ms/op 1.095x
native history-128 0.0417 → 0.0337 ms/op 0.946x
native embedMany 7.2164 → 7.6519 ms/op 1.055x
wasm agent-3x4 11.9890 → 20.9852 ms/op 1.807x REGRESSION
wasm team-3 10.4404 → 18.2337 ms/op 1.737x REGRESSION
wasm program-4 6.9140 → 11.5508 ms/op 1.596x REGRESSION
wasm tool-dispatch 0.5354 → 0.6743 ms/op 1.280x
wasm history-128 0.0204 → 0.0218 ms/op 1.160x
wasm embedMany 5.8838 → 6.3523 ms/op 1.107x
```

### Int50 tool dispatch

Three interleaved runs with 31 rounds each yielded median paired ratios of 1.149× native and 1.428× WASM. WASM exceeds 1.15×. The reviewer requested delivery for an integration decision. Both backends remained below 2× against int32y.

```
native tool-dispatch 0.4731 → 0.5334 ms/op 1.149x 
wasm tool-dispatch 0.5605 → 0.7412 ms/op 1.371x 
native tool-dispatch 0.4368 → 0.5678 ms/op 1.150x 
wasm tool-dispatch 0.3317 → 0.4785 ms/op 1.502x REGRESSION
native tool-dispatch 0.6420 → 0.6851 ms/op 1.098x 
wasm tool-dispatch 0.3484 → 0.4656 ms/op 1.428x 
```
