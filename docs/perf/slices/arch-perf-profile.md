# Arch recovery profile

I profiled the arch-4 correctness build before the recovery edits. Publication dominates the wrapped agent. Its dynamic extent alone exceeds both whole-workload ceilings even with nested named entries excluded. Publication also exceeds both ceilings for the ordinary agent. Team runs did not enter toolFlow or descriptorGraph. No adjustment to the tool or program code can clear these gates in isolation.

Within this lane, around dispatch dominates hook work, followed by policy execution. Both duplicate state binding for next callbacks that already have a host wrapper. Tool results and nested program arguments also cross back into the same Rust runtime through descriptorGraph. Program start and authority checks repeatedly retrieve private fields.

## Measurement

I ran Node with --cpu-prof --cpu-prof-interval=200 on the offline crossings fixtures. Each backend and workload used its own process, with 20 warmups and 80 checked iterations. I joined cumulative profile timeDeltas to monotonic entry and exit timestamps from the crossings proxy, charging each interval to its innermost active entry. The table estimates sampled microseconds per operation including instrumentation, pauses and synchronous callbacks. It cannot split opaque native frames. Other includes asynchronous continuations outside named entries. Small samples can round to zero. Only the main surrounding entries and lane operations are shown. These estimates are diagnostic, independent of the uninstrumented paired smoke.

| Workload and active entry | Native µs | WASM µs |
|---|---:|---:|
| agent-3x4 AgentSessionEngine.resumeTurn | 3895 | 4459 |
| agent-3x4 descriptorGraph | 518 | 558 |
| agent-3x4 other | 5496 | 4555 |
| agent-3x4 runEffects.bindEffects | 940 | 707 |
| agent-3x4 runEffects.publication | 5353 | 3932 |
| agent-3x4 sessionFlow | 1211 | 1110 |
| agent-3x4 tool.dispose | 441 | 388 |
| agent-3x4 tool.execute | 618 | 538 |
| agent-3x4 tool.prepareCall | 349 | 252 |
| agent-wrapped AgentSessionEngine.resumeTurn | 9241 | 13569 |
| agent-wrapped descriptorGraph | 482 | 537 |
| agent-wrapped other | 11511 | 10466 |
| agent-wrapped runEffects.bindEffects | 824 | 662 |
| agent-wrapped runEffects.publication | 18486 | 15586 |
| agent-wrapped sessionFlow | 1269 | 1233 |
| agent-wrapped tool.around | 2269 | 2538 |
| agent-wrapped tool.before | 324 | 206 |
| agent-wrapped tool.capability | 402 | 240 |
| agent-wrapped tool.capture | 20 | 27 |
| agent-wrapped tool.classify | 144 | 186 |
| agent-wrapped tool.dispose | 198 | 177 |
| agent-wrapped tool.execute | 775 | 689 |
| agent-wrapped tool.outcome | 191 | 250 |
| agent-wrapped tool.perform | 1194 | 1131 |
| agent-wrapped tool.prepareCall | 276 | 395 |
| agent-wrapped tool.reserve | 89 | 125 |
| agent-wrapped tool.wave | 359 | 378 |
| program-4 AgentSessionEngine.resumeTurn | 1024 | 2177 |
| program-4 descriptorGraph | 172 | 408 |
| program-4 other | 2519 | 3483 |
| program-4 runEffects.bindEffects | 336 | 271 |
| program-4 runEffects.openTurn | 1094 | 1586 |
| program-4 runEffects.publication | 2049 | 2635 |
| program-4 tool.authorityGeneration | 58 | 50 |
| program-4 tool.authorityPlain | 41 | 110 |
| program-4 tool.authorityPlainBody | 127 | 372 |
| program-4 tool.authoritySource | 114 | 238 |
| program-4 tool.classify | 10 | 27 |
| program-4 tool.dispose | 13 | 26 |
| program-4 tool.execute | 127 | 277 |
| program-4 tool.prepareCall | 20 | 16 |
| program-4 tool.programOpen | 17 | 5 |
| program-4 tool.programResult | 43 | 92 |
| program-4 tool.programStart | 445 | 843 |
| program-4 tool.publish | 147 | 182 |
| program-4 tool.render | 3 | 0 |
| program-4 tool.takeSlot | 3 | 18 |
| team-3 TeamSessionEngine.apply | 1389 | 2300 |
| team-3 managedFlow | 2504 | 3047 |
| team-3 other | 3234 | 4029 |
| team-3 runEffects.bindEffects | 984 | 883 |
| team-3 runEffects.publication | 1348 | 1492 |
| team-3 sessionFlow | 1420 | 1844 |

## Entry counts

The probe splits coreJsGlue on its operation and runEffects on its action. It also instruments cached tool methods. Named rows count entries. Low rows gate the native perf FIFO and WASM import counter to that operation, pausing across nested instrumented calls. I cross-checked WASM against the active-entry import counts. The low rows are partial breakdowns, so whole-workload ceilings apply only to the totals in the arch-4 report.

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8882 (+138)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2918 (+138)
Allowlist added: none   Allowlist removed: none
Changed files: 16   Changed tests: 2
Crossings agent-3x4 AgentSessionEngine.resumeTurn named: native 18 / WASM 18
Crossings agent-3x4 descriptorGraph low: native 660 / WASM 684
Crossings agent-3x4 descriptorGraph named: native 12 / WASM 12
Crossings agent-3x4 runEffects.bindEffects named: native 3 / WASM 3
Crossings agent-3x4 runEffects.publication low: native 3612 / WASM 2976
Crossings agent-3x4 runEffects.publication named: native 18 / WASM 18
Crossings agent-3x4 sessionFlow named: native 21 / WASM 21
Crossings agent-3x4 tool.dispose low: native 57 / WASM 51
Crossings agent-3x4 tool.dispose named: native 3 / WASM 3
Crossings agent-3x4 tool.execute low: native 252 / WASM 348
Crossings agent-3x4 tool.execute named: native 12 / WASM 12
Crossings agent-3x4 tool.prepareCall low: native 204 / WASM 192
Crossings agent-3x4 tool.prepareCall named: native 12 / WASM 12
Crossings agent-wrapped AgentSessionEngine.resumeTurn named: native 90 / WASM 90
Crossings agent-wrapped descriptorGraph low: native 660 / WASM 684
Crossings agent-wrapped descriptorGraph named: native 12 / WASM 12
Crossings agent-wrapped runEffects.bindEffects named: native 3 / WASM 3
Crossings agent-wrapped runEffects.publication low: native 18261 / WASM 14517
Crossings agent-wrapped runEffects.publication named: native 90 / WASM 90
Crossings agent-wrapped sessionFlow named: native 21 / WASM 21
Crossings agent-wrapped tool.around low: native 2148 / WASM 1956
Crossings agent-wrapped tool.around named: native 36 / WASM 36
Crossings agent-wrapped tool.before low: native 372 / WASM 264
Crossings agent-wrapped tool.before named: native 12 / WASM 12
Crossings agent-wrapped tool.capability low: native 120 / WASM 60
Crossings agent-wrapped tool.capability named: native 60 / WASM 60
Crossings agent-wrapped tool.capture low: native 36 / WASM 30
Crossings agent-wrapped tool.capture named: native 1 / WASM 1
Crossings agent-wrapped tool.classify low: native 48 / WASM 36
Crossings agent-wrapped tool.classify named: native 12 / WASM 12
Crossings agent-wrapped tool.dispose low: native 57 / WASM 51
Crossings agent-wrapped tool.dispose named: native 3 / WASM 3
Crossings agent-wrapped tool.execute low: native 252 / WASM 348
Crossings agent-wrapped tool.execute named: native 12 / WASM 12
Crossings agent-wrapped tool.outcome low: native 108 / WASM 96
Crossings agent-wrapped tool.outcome named: native 12 / WASM 12
Crossings agent-wrapped tool.perform low: native 1044 / WASM 948
Crossings agent-wrapped tool.perform named: native 24 / WASM 24
Crossings agent-wrapped tool.prepareCall low: native 204 / WASM 192
Crossings agent-wrapped tool.prepareCall named: native 12 / WASM 12
Crossings agent-wrapped tool.reserve low: native 24 / WASM 12
Crossings agent-wrapped tool.reserve named: native 12 / WASM 12
Crossings agent-wrapped tool.wave low: native 444 / WASM 324
Crossings agent-wrapped tool.wave named: native 24 / WASM 24
Crossings program-4 AgentSessionEngine.resumeTurn named: native 5 / WASM 5
Crossings program-4 descriptorGraph low: native 496 / WASM 513
Crossings program-4 descriptorGraph named: native 9 / WASM 9
Crossings program-4 runEffects.bindEffects named: native 1 / WASM 1
Crossings program-4 runEffects.openTurn named: native 1 / WASM 1
Crossings program-4 runEffects.publication low: native 2237 / WASM 1799
Crossings program-4 runEffects.publication named: native 5 / WASM 5
Crossings program-4 tool.authorityGeneration low: native 86 / WASM 52
Crossings program-4 tool.authorityGeneration named: native 10 / WASM 10
Crossings program-4 tool.authorityPlain low: native 128 / WASM 116
Crossings program-4 tool.authorityPlain named: native 4 / WASM 4
Crossings program-4 tool.authorityPlainBody low: native 112 / WASM 92
Crossings program-4 tool.authorityPlainBody named: native 4 / WASM 4
Crossings program-4 tool.authoritySource low: native 232 / WASM 160
Crossings program-4 tool.authoritySource named: native 8 / WASM 8
Crossings program-4 tool.classify low: native 4 / WASM 3
Crossings program-4 tool.classify named: native 1 / WASM 1
Crossings program-4 tool.dispose low: native 12 / WASM 9
Crossings program-4 tool.dispose named: native 1 / WASM 1
Crossings program-4 tool.execute low: native 90 / WASM 129
Crossings program-4 tool.execute named: native 5 / WASM 5
Crossings program-4 tool.prepareCall low: native 15 / WASM 14
Crossings program-4 tool.prepareCall named: native 1 / WASM 1
Crossings program-4 tool.programOpen low: native 15 / WASM 7
Crossings program-4 tool.programOpen named: native 1 / WASM 1
Crossings program-4 tool.programResult low: native 56 / WASM 32
Crossings program-4 tool.programResult named: native 4 / WASM 4
Crossings program-4 tool.programStart low: native 455 / WASM 340
Crossings program-4 tool.programStart named: native 4 / WASM 4
Crossings program-4 tool.publish low: native 45 / WASM 45
Crossings program-4 tool.publish named: native 1 / WASM 1
Crossings program-4 tool.render low: native 11 / WASM 10
Crossings program-4 tool.render named: native 1 / WASM 1
Crossings program-4 tool.takeSlot low: native 6 / WASM 5
Crossings program-4 tool.takeSlot named: native 1 / WASM 1
Crossings team-3 TeamSessionEngine.apply named: native 4 / WASM 4
Crossings team-3 managedFlow named: native 9 / WASM 9
Crossings team-3 runEffects.bindEffects named: native 4 / WASM 4
Crossings team-3 runEffects.publication low: native 888 / WASM 756
Crossings team-3 runEffects.publication named: native 4 / WASM 4
Crossings team-3 sessionFlow named: native 41 / WASM 41
```

## Recovery scope

Target tool_flow around and invocation dispatch, body rendering, program requests and authority, plus their private host ports and the descriptor walker. Pass the cached entry and private action directly to the existing next wrapper. Keep escaped next callbacks unique and leave adoption and timers in place. Call the existing Rust descriptor walk directly with the captured reflection handles from the host. This should eliminate one named descriptorGraph reentry per checked tool result and per nested arguments object. Prefer native named property access for short program frames. No TS conversion or allowlist change.

The publication owner needs a separate change to how effect state survives resume. Avoid round-tripping inactive publication metadata on every engine transition. The team owner needs to address managed and session dispatch separately.
