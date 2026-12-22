# Runtime 8

## Scope

I evaluated session leases, engine options, team catalog and turn ports first. This slice removes run-session-lease.ts and moves settlement, cleanup and failure handling into the Rust session flow. The session host holds the live handles. Rust obtains option grants directly. The generated session options facade still imports the capture functions from run-engine.ts. Catalog and turn ports are unchanged.

The managed team now owns progress scheduling, steering and setup waits, generation ordering, launch and cancellation in Rust. The audited member-effects, waits and progress modules retain host capabilities for promises, abort signals, timers, observers and JS values. Removing these modules also requires removing their allowlist entries. The meter rejects stale entries and the lane cannot change that list.

## Performance

The first stock comparison missed the native team-3 limit against int32y. The revised implementation stores the port, prepared worker and timeout at registration. Launch uses these slots directly, with the timeout applied after setup for an unprepared worker. Rust calls its own registration, cancellation and disposal paths directly. Only ready and cancel need connection callbacks for the JS host. The host caches the field list for each private callback group.

The stock smoke logs below use the int32y archive and a pre-change runtime-7 build. The supplemental team run includes team-12 against runtime-7. The stock script labels use its own thresholds. Option B governs this slice. The crossing warnings are preserved in the report.

All workloads passed the requested timing limits. The stock script exits with a regression flag against int32y because it uses a stricter threshold. Native team-3 remains close to the requested limit. Native history-128 was also flagged against int32y and was faster than runtime-7.

## Verification

Type checking, public API parity, generated facade checks, Rust boundaries, formatting and strict workspace and WASM Clippy passed. The focused default, native and WASM runs passed. Session, live and managed getter comparisons and the stock runtime proof passed on both backends against runtime-7.

The full default run passed. The full forced-native run had a single timeout in the large image history test. The entire image-retention file passed on its isolated forced-native retry with the original timeout. The evidence directory includes both logs and the first comparison.

## Slice report

~~~text
Base: 21b4130ace9499beb8573f3b58aeba3e03932428   Head: ec46fd682046f2921fc24d479bcd29207d3d0cab
Handwritten core TS: 8200 → 7942 (-258)   Files deleted: 1   Files added: 0
Debt (secondary): 2746 → 2618 (-128)
Allowlist added: none   Allowlist removed: none
Changed files: 36   Changed tests: 4
Deleted: internal/rust-host/run-session-lease.ts
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 19618 / WASM 16903 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5832 / WASM 4826 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8417 / WASM 7816 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 8627 / WASM 7846 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 22316 / WASM 19573 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1359 / WASM 1263 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
~~~

## Stock against int32y

~~~text
native agent-3x4 8.9749 → 16.9887 ms/op 1.898x REGRESSION
native team-3 8.5678 → 16.8078 ms/op 1.962x REGRESSION
native program-4 6.7432 → 10.8387 ms/op 1.616x REGRESSION
native tool-dispatch 0.7546 → 0.8352 ms/op 1.102x
native history-128 0.0397 → 0.0671 ms/op 1.699x REGRESSION
native embedMany 5.5175 → 5.9766 ms/op 1.050x
wasm agent-3x4 9.3368 → 16.0407 ms/op 1.760x REGRESSION
wasm team-3 7.3625 → 13.1646 ms/op 1.774x REGRESSION
wasm program-4 5.6806 → 7.9622 ms/op 1.442x
wasm tool-dispatch 0.2987 → 0.3251 ms/op 1.075x
wasm history-128 0.0157 → 0.0156 ms/op 0.974x
wasm embedMany 6.8684 → 6.9098 ms/op 1.014x
~~~

## Stock against runtime-7

~~~text
native agent-3x4 17.0441 → 17.5488 ms/op 1.032x
native team-3 14.9594 → 14.6618 ms/op 1.021x
native program-4 11.1452 → 11.1594 ms/op 1.001x
native tool-dispatch 0.7272 → 0.7432 ms/op 1.001x
native history-128 0.0262 → 0.0213 ms/op 0.889x
native embedMany 6.0740 → 6.3295 ms/op 1.026x
wasm agent-3x4 18.2718 → 18.4092 ms/op 1.013x
wasm team-3 17.0626 → 16.8640 ms/op 1.013x
wasm program-4 9.2767 → 9.2091 ms/op 1.008x
wasm tool-dispatch 0.3533 → 0.3354 ms/op 1.024x
wasm history-128 0.0226 → 0.0225 ms/op 1.052x
wasm embedMany 6.3134 → 6.2958 ms/op 1.017x
~~~

## Supplemental teams against runtime-7

~~~text
native team-3 17.0321 → 16.8632 ms/op 1.014x
native team-12 19.6596 → 20.2697 ms/op 1.031x
wasm team-3 11.7546 → 12.2514 ms/op 1.014x
wasm team-12 20.9051 → 19.9946 ms/op 0.984x
~~~
