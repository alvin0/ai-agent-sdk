# Wire recovery profile on int33a

Conversion is paused. The earlier smoke comparison used a stored baseline captured under different load. Its pass is withdrawn. Run `P1_AGENT_ROUNDS=7 node scripts/perf/p1-smoke.mjs --prior /tmp/w75/b1base` against the built checkout. Each backend loads both SDKs, checks matching canonical outputs and measures alternating AB/BA batches after warmup. The decision uses the median of the within-round ratios. The two displayed times are separate medians. Recording writes the pairs as evidence only. The unchanged checkout fails all three recovery workloads on both backends.

## Attribution before edits

`node scripts/perf/crossings.mjs --prior /tmp/w75/b4parent --detail entries.json --out counts.json` reproduced the checked-in int33a totals exactly. Detail counts imports against the innermost active named entry. Work after suspension outside those calls stays unattributed.

| Operation | Native named calls/op | WASM imports/op |
| --- | ---: | ---: |
| agent-3x4 publication | 18 | 2976 |
| agent-3x4 effect setup | 3 | 747 |
| agent-3x4 model input | 6 | 307 |
| program-4 publication | 5 | 1799 |
| program-4 open turn | 1 | 795 |
| team-3 effect setup | 4 | 969 |

The harness repeated each offline fixture in a fresh process under Node CPU profiling at 100 µs intervals. Nearest visible run_effects frame, as a fraction of all WASM process samples including startup and asynchronous work, gives the following approximate CPU shares. Agent host and lease calls accounted for 2059 and 1328 of 23069 samples, bind for 467 and the publication pair for 853. Program receive_turn, host, lease and live::invoke accounted for 1737, 1110, 816 and 681 of 14143. Team host, engine startup and bind accounted for 1068, 319 and 314 of 20428. These include callees where no deeper wire symbol was visible.

Native Node profiles stop at bundled JS frames. Matching source offsets in the archived session bundle gives these self samples, including opaque native work charged to the calling JS frame. The first two rows enter multiple modules and cannot all be credited to wire.

| JS call site | agent-3x4 | program-4 | team-3 |
| --- | ---: | ---: | ---: |
| runEffects dispatcher | 2231 | 1713 | 1347 |
| resumeTurn with JSON packet | 3641 | 1140 | — |
| applyEffects | 918 | 887 | — |
| sessionFlow | 1008 | — | 1218 |
| All samples | 20333 | 11987 | 15756 |

Dashes indicate sites outside the extracted leading frames. Supplementary native cycles with DWARF stacks showed engine frames in 594 of 3064 agent samples including host, field and next_publication. Sampling Node-API uprobes and grouping the first resolved run_effects frame in a stack prefix found engine in 20996/36758 agent, 17153/34785 program and 13320/36040 team samples. Agent next_publication led named engine methods (2907), followed by field (1342) and publication_reply's visitor (1309). Program next_publication and pin_turn contributed 1204 and 1139, plus 1825 in live::invoke. These are diagnostic samples, not per-op counters.

## Recovery target

Remove intermediate action encoding in the turn opener and repeated callback allocation in engine setup and publication. Preserve receiver, argument order, iterator close and asynchronous ordering. The target is fewer host imports and Node-API calls for publication and turn setup. Independent sessionFlow imports already exceed the agent ceiling and managedFlow alone exceeds the team ceiling. Even complete removal of wire cannot bring these workloads under their limits by itself.
