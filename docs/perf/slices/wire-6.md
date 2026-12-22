# Wire binding corrections

This is the correctness follow-up to the held wire-5 conversion. The scope is the shared record contract, the literal builders in compaction and other glue modules, the WASM capture table and instance checks. No additional conversion or allowlist changes are included.

Computed fields use own data properties with a null-prototype descriptor. Native keeps its batched definitions. The audit distinguishes fields assembled on newly created records from later state transitions and assignments to caller objects. Compaction assembles ordered optional fields before creating its records and defines additions to spread copies.

Startup captures private intrinsics. Explicit live global reads remain observable. The test counter also captures its own apply function to avoid adding a call under instrumentation. The retained tool result and provenance intentionally use public freeze. The separate synchronous tool round, managed dependency setup and invalid callback probes expect no patched calls.

## Approved redesign on int33d

The combined wire-5 and wire-6 candidate uses a private bind operation at callback creation sites. Both carriers invoke the captured bind function directly. The WASM startup code installs captured members on private handles and uses a captured call function for invocation. Ordinary reads no longer check a callback registry or look up keys in the intrinsic table. User methods, including the span end method, retain live bind lookup. A span regression test checks getter count and receiver identity.

The canonical history check reads the live species descriptor from the actual array constructor after checking constructor identity. The private Array handle inherits that property, so inspecting its own descriptor had disabled history indexing on WASM.

## Combined wire-5 and wire-6 verification

The int33d control uses the existing runtime lane archive. Its native binary matched the independently built int33d wire binary byte for byte. The candidate used ABI 962 and sequential Cargo builds. Interleaved smoke ran with P1_AGENT_ROUNDS=51. The smoke script flags ratios over its original threshold. The approved limits are 1.15× against int33d and 2× against int32y. Both comparisons pass.

### int33d

~~~
native agent-3x4 14.7262 → 14.4735 ms/op 1.025x
native team-3 13.3897 → 12.7711 ms/op 0.948x
native program-4 8.8070 → 8.8816 ms/op 0.990x
native tool-dispatch 0.5679 → 0.5917 ms/op 0.963x
native history-128 0.0211 → 0.0239 ms/op 1.044x
native embedMany 5.7959 → 5.6569 ms/op 1.031x
wasm agent-3x4 21.7551 → 22.4636 ms/op 1.038x
wasm team-3 14.4388 → 14.5229 ms/op 1.017x
wasm program-4 8.8742 → 9.3356 ms/op 1.036x
wasm tool-dispatch 0.4145 → 0.4627 ms/op 1.105x
wasm history-128 0.0289 → 0.0281 ms/op 1.037x
wasm embedMany 6.4588 → 6.8134 ms/op 1.041x
~~~

### int32y

~~~
native agent-3x4 8.6647 → 16.0565 ms/op 1.801x REGRESSION
native team-3 6.4542 → 11.2644 ms/op 1.728x REGRESSION
native program-4 4.9643 → 7.8766 ms/op 1.652x REGRESSION
native tool-dispatch 0.6936 → 0.7783 ms/op 1.114x
native history-128 0.0205 → 0.0205 ms/op 1.075x
native embedMany 5.8549 → 6.2659 ms/op 1.064x
wasm agent-3x4 11.1003 → 18.4609 ms/op 1.727x REGRESSION
wasm team-3 8.9445 → 15.1049 ms/op 1.665x REGRESSION
wasm program-4 7.7192 → 11.9065 ms/op 1.556x REGRESSION
wasm tool-dispatch 0.6878 → 0.7789 ms/op 1.118x
wasm history-128 0.0256 → 0.0277 ms/op 1.046x
wasm embedMany 5.9632 → 6.5965 ms/op 1.064x
~~~

### Checks on the combined candidate

The forced native suite ran once with VITEST_MAX_WORKERS=1 and an explicit Vitest worker limit to override the forced config. Timing seeds 23 and 24 passed in 732 ms and 721 ms. Both full suites passed with 8,140 tests and four skipped each. Both focused runs passed, including the private codec, prototype, instance and history probes. The getter logs, public API comparison, retention checks, TypeScript, generated types, CLI build, strict workspace and WASM Clippy checks, formatting and boundaries passed. Native and WASM fixture SHA-256 matched at 877d554f93acaad55dd0d8e89d081c1eefb04f757c0741da573c1ae932b75c10.

### Combined slice report against int33d

The over-ceiling rows are warnings under option B. The team counts are single probe observations. Runtime reported that the WASM name cache can cause variation across repetitions, queued separately for wire-7.

~~~
Base: d553e1ba1946869fa7c49c9fa2239355a23d2e64   Head: worktree
Handwritten core TS: 8929 → 8644 (-285)   Files deleted: 0   Files added: 0
Debt (secondary): 2782 → 2553 (-229)
Allowlist added: none   Allowlist removed: none
Changed files: 306   Changed tests: 2
Crossings tool-dispatch: native 750 / WASM 613 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 703 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18572 / WASM 18069 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5832 / WASM 5547 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7371 / WASM 7986 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6747 / WASM 7370 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17223 / WASM 16955 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1072 / WASM 1159 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4725 (ceiling 7686 / 6588)
~~~

## Earlier attempts on int33c

The first implementation built fresh descriptors. The revision reuses a private null-prototype descriptor, clears its value on success and failure, and shares the computed-key definition loop between carriers unless a carrier provides batched definitions. Both missed the WASM tool-dispatch limit against int33c. The revision clears the int32y limit and all other timing gates. The smoke tool's REGRESSION labels use its own historical threshold. Crossing warnings remain for agent-wrapped, program-4, agent-3x4, team-3, team-12 and reuse.

### Profile and proposed change for approval

I profiled the offline WASM tool-dispatch fixture with Node CPU profiling. The hottest named JavaScript import by aggregate self samples was WeakSet.add. Its heaviest stack ran through promise::reaction, Scope::wait_result and Running::drive. The profile also showed closure creation, captured invocation, property definition and Rust key hashing. The callback registry adds work to every reaction, even when the binding never needs the callback's bind or call member.

Replace callback registration and membership checks with explicit private callback binding operations at the Rust sites that create and bind callbacks. Use the captured bind and call functions directly at those sites. Leave user-supplied methods on the existing live lookup path. Resolve captured member keys only through explicit intrinsic operations so ordinary property reads avoid the table. Keep the record definitions and descriptor cleanup unchanged. Check getter order, callback identity, retention, patched globals, both full suites and both interleaved comparisons before reopening delivery. The reviewer subsequently approved this change.

## Historical interleaved evidence

### first/ab-b1base

```
native agent-3x4 7.8931 → 12.8291 ms/op 1.728x REGRESSION
native team-3 6.8783 → 12.1029 ms/op 1.747x REGRESSION
native program-4 5.2993 → 8.2592 ms/op 1.600x REGRESSION
native tool-dispatch 0.4831 → 0.5545 ms/op 1.168x
native history-128 0.0155 → 0.0129 ms/op 0.925x
native embedMany 5.1055 → 5.1227 ms/op 1.042x
wasm agent-3x4 10.2866 → 18.9505 ms/op 1.834x REGRESSION
wasm team-3 7.4754 → 14.2747 ms/op 1.851x REGRESSION
wasm program-4 7.1240 → 11.3024 ms/op 1.620x REGRESSION
wasm tool-dispatch 0.2703 → 0.5757 ms/op 2.044x REGRESSION
wasm history-128 0.0254 → 0.0265 ms/op 1.277x
wasm embedMany 5.4365 → 6.3616 ms/op 1.173x
```

### first/ab-cold1parent

```
native agent-3x4 12.5916 → 12.4833 ms/op 0.996x
native team-3 10.6706 → 10.8495 ms/op 1.016x
native program-4 7.8038 → 7.8332 ms/op 1.017x
native tool-dispatch 0.5555 → 0.5638 ms/op 1.033x
native history-128 0.0158 → 0.0154 ms/op 0.952x
native embedMany 5.5053 → 5.5371 ms/op 1.007x
wasm agent-3x4 14.7669 → 17.1146 ms/op 1.139x
wasm team-3 12.7603 → 14.6599 ms/op 1.143x
wasm program-4 8.4506 → 9.5730 ms/op 1.131x
wasm tool-dispatch 0.3779 → 0.6321 ms/op 1.707x REGRESSION
wasm history-128 0.0575 → 0.0593 ms/op 1.008x
wasm embedMany 5.4247 → 6.2723 ms/op 1.148x
```

### ab-b1base

```
native agent-3x4 7.8788 → 13.2137 ms/op 1.776x REGRESSION
native team-3 6.5289 → 11.6139 ms/op 1.731x REGRESSION
native program-4 5.4166 → 8.4128 ms/op 1.545x REGRESSION
native tool-dispatch 0.4566 → 0.5074 ms/op 1.158x
native history-128 0.0167 → 0.0178 ms/op 0.934x
native embedMany 4.9521 → 5.1201 ms/op 1.044x
wasm agent-3x4 13.3015 → 24.0702 ms/op 1.787x REGRESSION
wasm team-3 7.4775 → 13.0565 ms/op 1.718x REGRESSION
wasm program-4 6.0768 → 9.3416 ms/op 1.561x REGRESSION
wasm tool-dispatch 0.2293 → 0.3930 ms/op 1.613x REGRESSION
wasm history-128 0.0189 → 0.0226 ms/op 1.214x
wasm embedMany 5.1049 → 5.6903 ms/op 1.107x
```

### ab-cold1parent

```
native agent-3x4 12.2954 → 12.7635 ms/op 0.999x
native team-3 11.6577 → 11.5481 ms/op 1.003x
native program-4 8.1511 → 8.1661 ms/op 1.014x
native tool-dispatch 0.4814 → 0.4884 ms/op 1.025x
native history-128 0.0218 → 0.0203 ms/op 1.020x
native embedMany 4.8879 → 5.0254 ms/op 1.022x
wasm agent-3x4 15.1697 → 16.5037 ms/op 1.091x
wasm team-3 12.1078 → 13.0366 ms/op 1.070x
wasm program-4 8.1598 → 9.1665 ms/op 1.096x
wasm tool-dispatch 0.3621 → 0.5326 ms/op 1.400x
wasm history-128 0.0189 → 0.0190 ms/op 1.105x
wasm embedMany 5.2349 → 5.7460 ms/op 1.085x
```

## Verification scope

The timing runs above preceded a correctness fix for private constructor identity. The original private Array handle compared unequal to Array.prototype.constructor, disabling the optional history index. Constructor comparisons now recognize the original owner. Both history regressions passed on both carriers. The counts file and reports below use the corrected build. The timing hold remains in effect.

Native probing confirmed a TypeError with message "Constructor must be a function" and code ERR_NAPI_CONS_FUNCTION. The WASM path reproduces both. The optional terminal-accounting projection exercises the shared dynamic literal with inherited setters, non-writable names and a computed __proto__ key. The forced-backend test counter uses the original apply function so it does not contribute to spy counts.

Clippy, formatting, Rust boundaries, generated surfaces, TypeScript checking, public API, getter traces, shared fixture digests and retention probes passed. The broad native focus passed. The WASM embedding observation timeout passed on its isolated rerun.

The full default suite passed. The full forced-native gate remains open. The first run timed out in image retention and embedding observation. Both passed on the full rerun, where the research soak instead timed out on seed 23. Seed 24 then produced an offline fallback without synthesis. Vitest reported duplicate message IDs and an AlreadyStarted engine error. Both seeds passed together in isolation. The cause has not been established. The checkpoint is for review only.

## Report against 6b3f8ca5

```
Base: 6b3f8ca5   Head: worktree
Handwritten core TS: 8627 → 8627 (+0)   Files deleted: 0   Files added: 0
Debt (secondary): 2538 → 2538 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 239   Changed tests: 2
Crossings tool-dispatch: native 751 / WASM 756 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 866 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18599 / WASM 21407 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5852 / WASM 6719 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7310 / WASM 9471 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6749 / WASM 9217 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17225 / WASM 21322 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1072 / WASM 1443 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 5445 (ceiling 7686 / 6588)
```

## Report against efad681ca8fc2356f91ba3c112ab38911b83eb1f

```
Base: efad681ca8fc2356f91ba3c112ab38911b83eb1f   Head: worktree
Handwritten core TS: 8929 → 8627 (-302)   Files deleted: 1   Files added: 0
Debt (secondary): 2789 → 2538 (-251)
Allowlist added: none   Allowlist removed: none
Changed files: 249   Changed tests: 2
Deleted: internal/rust-host/run-stream-errors.ts
Crossings tool-dispatch: native 751 / WASM 756 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 866 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18599 / WASM 21407 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5852 / WASM 6719 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7310 / WASM 9471 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6749 / WASM 9217 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17225 / WASM 21322 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1072 / WASM 1443 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 5445 (ceiling 7686 / 6588)
```
