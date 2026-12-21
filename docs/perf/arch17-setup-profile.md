# Arch17 · setup and program launch profiles

**Prioritize Copilot adapter construction for provider setup and the shared message/journal record for program setup.** Copilot construction alone accounts for about four fifths of the isolated P23 setup gap. In a program turn, creating and appending the first message costs an extra 123 µs native and 181 µs WASM. The largest single program gap is the transition from tool-call to user execute at +99 / +142 µs. A faster string codec alone would leave most of that work untouched.

Worktree `4f6ac96f`, Node 24.13.0 on Linux x64, scripted adapters, prebuilt TS `65bdc1d`. The first two diagnostic windows exposed an older local release addon missing the merged property-key cache. I discarded their numbers, refreshed only native and core WASM at the worktree HEAD and checked all three lanes. Final artifact SHA-256 prefixes are `5b9c3311e324b606` and `403fccacaf590dba`. The final collection used a new quiet grant starting 2026-12-18 06:10:08 UTC. The request was released by 06:11:13. No SDK or provider changes.

See [Arch16 baseline](arch16-baseline.md), [core transfer inventory](arch16-core-inventory.md), [C8](runtime-c8.md) and [B34](wire-b34-time.md). The profiles explain this revision. B34 and C8 used different builds and phase contexts.

## Boundaries

`scripts/perf/arch17-setup.mjs <ts|native|wasm> <check|time|context|cpu|imports|probes> <file> [phase]` loads built packages, forcing and verifying core, chat and Responses bindings before and after execution. Direct dist resolution prevents Node package entry points from silently reinstalling the native addon over a WASM binding. Each lane runs in its own Node process. Check mode disables clock reads.

* Each synchronous batch has 32 fresh inputs. Setup and checks lie outside the interval. Message includes ID creation and freeze. Append receives a fresh History and user event with a real SDK message. Registry measures the default constructor. Register includes a fresh anonymous adapter class as in C8, with its registry prepared outside. Define receives a fresh read definition and object schema.
* Launch spans the public tool-call event to entry into program.execute. Every sample runs a fresh program-4 turn with four checked nested replies and a checked final answer. The launch clock excludes child calls. CPU profiles also mark setup inside these turns with a separate turn- prefix. This preserves live iterator, policy, grant, receipt and promise state. No worker is involved.
* P23 splits counting-store construction from copilotAdapter with a fresh offline fetch function. It excludes the retry wrapper, prepare and dispatch. No fetch is expected. Setup is the sum of both intervals per sample. The P23 harness omits fixture RNG and retry scaffolding.
* For timings use three rotated orders and report the median and range of the three process medians in elapsed µs. Each process drops 12 warmup batches before 48 measured batches, or 64 warmups before 160 individual launch and P23 cases. These isolated repeats differ from C8's interleaved phase CPU means and B34's per-seed CPU. Compare direction and attribution within a run, not absolute cross-study ratios.

## Elapsed µs per invocation

**Isolated** · median [min, max] of three process medians.

| Phase | TS | Native | WASM | Native − TS | WASM − TS |
| --- | ---: | ---: | ---: | ---: | ---: |
| createTextMessage | 13.59 [13.39, 13.90] | 19.47 [19.22, 19.85] | 21.91 [20.96, 29.61] | +5.88 | +8.33 |
| history.append | 12.44 [12.04, 12.56] | 32.55 [31.68, 37.03] | 42.37 [40.28, 45.72] | +20.11 | +29.92 |
| new ModelRegistry | 0.77 [0.64, 0.77] | 5.01 [4.61, 6.28] | 5.89 [3.77, 6.16] | +4.24 | +5.12 |
| registerAdapter | 3.89 [3.86, 4.06] | 7.87 [7.36, 8.60] | 7.19 [6.43, 7.30] | +3.98 | +3.29 |
| defineTool read | 4.52 [4.48, 4.53] | 7.34 [7.26, 7.44] | 6.50 [6.09, 6.57] | +2.82 | +1.98 |
| tool-call → execute | 38.69 [37.72, 39.33] | 138.40 [131.65, 174.29] | 170.62 [163.85, 171.27] | +99.72 | +131.93 |
| P23 store | 11.63 [11.50, 11.71] | 66.09 [65.55, 70.35] | 84.30 [82.16, 101.75] | +54.46 | +72.67 |
| P23 adapter | 86.86 [83.41, 88.02] | 300.90 [299.30, 323.69] | 390.59 [383.84, 482.87] | +214.04 | +303.73 |
| P23 combined | 98.95 [95.19, 100.02] | 368.71 [366.54, 394.05] | 477.30 [466.66, 587.43] | +269.75 | +378.35 |

**In a fresh program-4 turn** · median [Q1, Q3] of 30 means of 24 consecutive turns. Three rotating process orders, 160 warmups and 240 checked turns per lane per process. This second window puts operations back among unrelated setup, iterator and tool work. It includes definition object creation, as in C8. The phase gaps are more representative of the application. The two experiments do not separately identify JIT specialization, cache locality or GC effects.

| Phase | TS | Native | WASM | Native − TS | WASM − TS |
| --- | ---: | ---: | ---: | ---: | ---: |
| createTextMessage | 35.21 [31.37, 39.89] | 99.02 [92.54, 113.68] | 126.43 [115.43, 133.65] | +63.81 | +91.23 |
| history.append | 23.81 [22.02, 24.89] | 83.13 [77.73, 92.12] | 113.53 [106.84, 124.76] | +59.32 | +89.73 |
| new ModelRegistry | 6.06 [5.58, 7.05] | 30.18 [28.47, 33.79] | 32.46 [29.36, 35.51] | +24.12 | +26.40 |
| registerAdapter | 26.31 [25.02, 28.23] | 50.94 [47.16, 54.11] | 49.03 [46.83, 53.88] | +24.63 | +22.72 |
| defineTool read | 26.83 [25.03, 28.88] | 43.51 [37.89, 50.75] | 47.61 [42.41, 52.03] | +16.68 | +20.78 |
| tool-call → execute | 37.09 [36.24, 40.21] | 135.87 [126.59, 149.28] | 179.07 [163.65, 199.18] | +98.77 | +141.98 |

## Native CPU attribution

Linux perf cycles:u, 3,999 Hz with DWARF stacks and Node JIT names. 26,640 recorded samples before selecting main-thread intervals. No lost-sample warning. The table gives percent of in-window samples by exclusive symbol category. A zero means no separately attributed samples. Small cells are noisy, especially for registry construction.

| Phase | n | N-API | Binding | Rust rest | JSON | Alloc | Hash | Validation | SDK JS | Host JS | V8 | GC | Other |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| createTextMessage | 639 | 18.0 | 13.1 | 2.8 | 0 | 8.0 | 5.0 | 0 | 1.1 | 1.7 | 37.4 | 1.4 | 11.4 |
| history.append | 1104 | 5.4 | 1.2 | 6.1 | 20.9 | 8.9 | 8.0 | 0.2 | 5.5 | 0.9 | 36.1 | 1.3 | 5.5 |
| new ModelRegistry | 219 | 9.1 | 4.1 | 0 | 17.4 | 1.8 | 7.8 | 0 | 7.3 | 0.5 | 36.5 | 10.5 | 5.0 |
| registerAdapter | 335 | 14.6 | 2.4 | 0.6 | 4.5 | 8.4 | 0.6 | 0 | 2.1 | 0.9 | 49.0 | 13.1 | 3.9 |
| defineTool read | 290 | 13.4 | 3.4 | 0 | 2.1 | 4.8 | 5.5 | 1.0 | 7.6 | 0.7 | 39.7 | 16.2 | 5.5 |
| tool-call → execute | 913 | 11.6 | 8.8 | 10.2 | 9.3 | 4.2 | 6.2 | 0.2 | 5.5 | 1.3 | 38.3 | 0 | 4.4 |
| P23 store | 310 | 27.4 | 17.1 | 4.5 | 3.9 | 9.0 | 1.6 | 0 | 1.6 | 0 | 27.7 | 0 | 7.1 |
| P23 adapter | 1610 | 33.1 | 21.8 | 3.7 | 6.8 | 6.8 | 5.4 | 0.3 | 1.2 | 0.6 | 13.9 | 0 | 6.5 |
| Message in turn | 655 | 19.5 | 15.4 | 3.8 | 0 | 6.1 | 3.2 | 0 | 0.8 | 2.4 | 29.8 | 0 | 18.9 |
| Append in turn | 538 | 5.9 | 1.7 | 14.1 | 28.3 | 6.9 | 9.9 | 0.9 | 5.2 | 0.4 | 24.3 | 0 | 2.4 |
| Registry in turn | 253 | 10.3 | 2.8 | 0 | 9.5 | 0.8 | 7.1 | 0 | 6.7 | 0 | 41.1 | 19.4 | 2.4 |
| Register in turn | 340 | 15.9 | 3.2 | 1.8 | 7.4 | 1.2 | 2.6 | 0.9 | 4.4 | 0 | 60.6 | 0 | 2.1 |
| Define in turn | 257 | 10.1 | 3.1 | 0.4 | 5.4 | 0 | 2.7 | 1.9 | 17.1 | 1.6 | 56.4 | 0 | 1.2 |

N-API includes V8 work with an identifiable napi frame among the next seven callers, including re-entry. Binding covers the native adapter and napi-rs. Rust rest is remaining addon self time including glue. JSON includes both serde_json and V8 JSON symbols. Alloc covers recognizable allocation and free functions. Hash includes hash tables and V8 string hashing. Validation is a lower bound from named admission and validation symbols. Inlining hides some logic. SDK JS counts explicitly resolved package JIT frames. Other JS execution can be in V8 builtins or on callback stacks. Neither the entire residual nor every native binding sample is conversion work. The separate native Node CPU profile supplies JS caller names below, not an additive CPU share.

## WASM CPU attribution

Node V8 profiler, requested interval 60 µs. Percentage of selected samples. Import includes wasm-to-js stubs, generated import functions, their anonymous handler bodies and handleError. UTF covers identifiable string conversion helpers and immediate callees, including encoding and decoding. Glue is other sdk.js work. WASM includes compiled logic, allocation and binding conversion. Other includes Node builtins, fixture and unresolved frames.

| Phase | n | Import | UTF | Glue | WASM | SDK JS | GC | Other |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| createTextMessage | 1570 | 12.4 | 3.9 | 1.7 | 18.0 | 18.4 | 4.6 | 40.9 |
| history.append | 2416 | 0 | 2.2 | 1.8 | 38.6 | 47.0 | 3.0 | 7.4 |
| new ModelRegistry | 430 | 0 | 0.5 | 3.0 | 4.7 | 68.1 | 16.5 | 7.2 |
| registerAdapter | 530 | 0 | 0.4 | 4.0 | 10.8 | 48.7 | 11.1 | 25.1 |
| defineTool read | 580 | 0 | 0.5 | 3.4 | 2.1 | 57.9 | 27.8 | 8.3 |
| tool-call → execute | 2430 | 4.9 | 0.8 | 2.3 | 32.4 | 36.6 | 4.8 | 18.1 |
| P23 store | 452 | 30.1 | 4.9 | 0.4 | 37.8 | 2.0 | 0.2 | 24.6 |
| P23 adapter | 2187 | 36.3 | 3.5 | 0.5 | 44.4 | 6.6 | 3.9 | 4.8 |
| Message in turn | 1477 | 16.0 | 3.2 | 1.8 | 17.5 | 11.6 | 0 | 49.9 |
| Append in turn | 1370 | 0 | 0.5 | 3.6 | 50.9 | 40.1 | 0.4 | 4.5 |
| Registry in turn | 316 | 0 | 1.3 | 10.1 | 7.0 | 75.9 | 0.6 | 5.1 |
| Register in turn | 649 | 0 | 0.3 | 4.6 | 19.7 | 50.1 | 0.9 | 24.3 |
| Define in turn | 523 | 0 | 1.3 | 4.6 | 4.8 | 73.6 | 0.4 | 15.3 |

## Boundary counts and phase evidence

Timestamped Node-API uprobes totalled 31,523, matching the separate napi-count run over all 146 registered exports. Two Linux network napi_poll events in the wildcard recording were excluded. Per-call counts use only main-thread intervals, 64 invocations per synchronous phase and eight each for store, adapter and launch. WASM import counts use the same windows in a separate process. No explicit GC, yields or network in the phase harness.

| Per invocation | N-API total | get_element | get_property | create string | read string | call_function | WASM imports |
|---|---:|---:|---:|---:|---:|---:|---:|
| createTextMessage | 51 | 16 | 1 | 4 | 8 | 5 | 31 |
| history.append | 10 | 0 | 0 | 0 | 2 | 0 | 0 |
| new ModelRegistry | 7 | 0 | 0 | 1 | 0 | 0 | 0 |
| registerAdapter | 8 | 0 | 0 | 0 | 2 | 0 | 0 |
| defineTool read | 36 | 12 | 0 | 1 | 4 | 0 | 0 |
| tool-call → execute | 45 | 7 | 4 | 2 | 5 | 2 | 15 |
| P23 store | 184 | 48 | 12 | 8 | 22 | 20 | 191 |
| P23 adapter | 933 | 257 | 145 | 41 | 45 | 104 | 835 |

Selected columns do not sum to total. String columns combine encodings. get_named_property was zero inside these windows. The cached-key path in `rust/native/src/js_glue/property.rs` can read keys by array index and then use get_property. An element access need not be a user getter. A zero import count still permits JS calls into WASM, copies and return conversion.

Rows marked “in turn” show the same setup phases inside 1,600 complete turns following the microbenchmarks. The other setup rows use 7,168 invocations per synchronous phase and 640 P23 constructions. Launch always occurs within the complete turn. The following observations use those `turn-*` windows where indicated. V8 source-map locations identify the enclosing JS function, including time charged to its call into an addon. Treat those locations as caller evidence. Perf and Node percentages have separate denominators.

* **Message.** `rust/core/src/js_glue/message.rs:5–28` builds the block, source, array and public message through host operations and invokes ID generation and freeze. There is no constructor JSON round trip. In-turn N-API plus native binding reached 34.9% of 655 samples. In WASM 16.0% of 1,477 samples were import bodies. Node's structuredClone and randomFillSync together took 275/483 TS, 560/1,389 native and 678/1,477 WASM samples. All lanes pay for entropy and detachment. Additional construction and callback plumbing are the candidate-specific cost. C8 trial C reduced calls without a reliable end-to-end win.
* **Append.** `initial-history.ts:68–87` measures, clones, measures again and stringifies a seed. `run_engine/session/shared_history.rs:32–51` decodes it, restores the log and validates the first user row. In-turn native JSON was 28.3% of 538 samples. In-turn WASM spent 50.9% in compiled code, with serde-named functions alone at 333/1,370 samples. Isolated WASM showed 258/2,416 samples in malloc-named functions. Host capture and repeated representation changes dominate the opportunity despite zero WASM imports. This is first append, not the 10,000-row steady journal.
* **Registry construction.** The default policy result is parsed and frozen, the route store created and identity installed (`run-engine-registry.ts:24–55`). Eight native N-API-category samples had napi_wrap as their nearest API and seven had type_tag_object. The dominant WASM turn caller was bindRunEngineRegistry (169/316 samples), with only 7.0% in compiled WASM. C8 measured about 4 µs for admission alone. Construction includes substantial host state and default materialization beyond that admission.
* **Registration.** The public interval includes the anonymous adapter class, route and capability capture (`route-admission.ts:22–83`) and exchange of a JSON packet for typed slots (`registry-route-store.ts:53–74`). Creating the external buffer accounted for 31 of 49 isolated native N-API-category samples. In-turn WASM had 144/649 samples at route-admission.ts:27 and 114 at registry-route-store.ts:53. A one-row exchange still allocates the bulk result carrier. The class itself is common fixture cost.
* **Definition.** The read schema is tiny. The descriptor walk, detached freeze and byte-width checks in `agent/tool/schema-snapshot.ts:20–96` precede Rust classification. Twelve element reads and twelve uint32 conversions make up two thirds of native calls. In-turn WASM spent 73.6% in SDK JS and 4.8% in compiled code, with 270/523 samples in the snapshot and visit functions. Isolated GC shares of 16.2% native and 27.8% WASM are workload-order sensitive. In-turn WASM GC was 0.4%. No evidence justifies relaxing validation.
* **Launch.** The interval begins after delivery of the public tool-call. It includes preparation, execution-mode selection, revision lease, prepared receipt, portal creation and cancellation scope. No nested read or QuickJS worker runs inside it. Native Node sampling attributed 511/2,028 samples to run-channels.ts:23 and 240 to run-catalog-capabilities.ts:14. TS hotspots were schedule dispatch and program grant handling. WASM samples included 140 at run-engine-effects.ts:365, 139 at run-engine-history-packet.ts:16, 95 at run-program-host.ts:45 and 80 at AbortSignal.any. Serde-named functions took 210/2,430. Launch combines re-entry and data conversion with real signal and capability setup. String helpers alone were 0.8%.
* **P23.** Store creation clones initial data, binds read and commit and calls defineCredentialStore (`js_glue/provider/memory_credentials.rs`). Construction then captures the live store, builds router, limits, token cache, dialect and auth and creates the HTTP provider (`copilot_surface.rs:8–18`, `copilot_adapter.rs:13–69`). Of 1,610 native adapter samples, 155 had nearest napi_call_function and 91 napi_get_property inside the N-API category. The adapter made 186 WASM key reads, 127 sets and 78 calls. WASM imports and compiled code accounted for 80.7% combined. B34's setup includes these operations among full generated cases on an earlier build. The isolated excess here is +270 / +378 µs versus B34's +1,657 / +3,127 µs. Neither difference measures token exchange, retries or fetch. Do not treat the cross-study change as a speedup.

## Cross-check against the fixed baseline

Arch16 program-4 wall medians were 3.348 / 2.607 / 4.497 ms (TS / native / WASM), paired 1.28× / 0.74×. Adding the six **in-turn** phase differences gives approximately +287 µs native and +393 µs WASM. That is compatible with a native win elsewhere in the turn. It explains only about one third of the 1.149 ms WASM deficit in scale. The remaining stream, event, child and terminal work needs a whole-turn profile. Independent medians from different processes do not form an accounting identity. The six windows cover 157 of the baseline's 349 native calls and 46 of 46 WASM imports by count. The rest of the WASM cost can still include JS→WASM transfers, warm execution and allocation.

The cold fixture is a different operation. It defines an agent, creates the registry, opens a session, runs a short turn and closes. Five fresh processes per lane repeated that fixture with subphase marks after import. Each cell is an independent median in ms.

| Lane | Define agent | Registry + route | Open | Run | Close | First total | Arch16 first | Second total | Arch16 second |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| TS | 0.89 | 0.53 | 2.24 | 21.36 | 0.16 | 25.21 | 29.18 | 4.00 | 6.23 |
| Native | 1.11 | 0.92 | 3.41 | 7.23 | 0.40 | 13.10 | 13.93 | 1.63 | 1.77 |
| WASM | 16.35 | 2.27 | 13.72 | 31.78 | 3.47 | 69.01 | 65.51 | 2.46 | 2.42 |

The first WASM deficit is distributed across definition, open and run. Registry plus route contributes only about 1.7 ms over TS. Reusing the definition and registry still leaves a fresh session, yet WASM open falls to 0.86 ms and run to 1.39 ms. First-use initialization is a separate investigation. This split does not distinguish lazy compilation from data initialization.

## Ranked redesign experiments

These ranks use the observed excess as a scale for potential savings, not a prediction that every microsecond is removable. Keep direct host effects, original getter and callback order, fresh public identities and original errors. Check cold and reused variants and require the paired +3% gate.

| Rank | Ownership change | Gap scale native / WASM, µs | Confidence and decisive test |
|---|---|---:|---|
| 1 | Copilot plan and credential handle. Capture options once in observable order. Keep mutable token state private to the adapter and Rust-owned. Supply host store, fetch and observer references only where needed. | 270 / 378 per P23 setup | High for carrier overhead, medium for recovery. Measure store and adapter separately and check concurrent credential isolation. |
| 2 | Share an admitted Rust message record and validated width with the journal. Materialize one immutable public view. Keep defensive capture for arbitrary caller events. | 123 / 181 combined | High for duplicated representation, medium for savings. Test detached graphs, lone UTF-16 units, ID freshness and append limits. |
| 3 | Bind a versioned program grant and static visibility projection to the Rust catalog. Carry a launch permit on the parent effect where no user policy or dynamic getter intervenes. | 99 / 142 | Medium. Verify nested cancellation, stale generations, interceptor order and public tool-call timing. |
| 4 | Combine immutable registry defaults and a versioned route handle with scalar admission for one route. Retain middleware and adapter references in JS. | 49 / 49 combined | Medium. Compare single and bulk registrations, overrides and default identity. |
| 5 | Retain bounded schema, widths and validation result under an immutable definition ID for catalog reuse. | 17 / 21 for fresh read | Low on this single fresh definition. Measure subsequent grants and catalog captures too. |

## Reproduction and interpretation

Use a granted quiet window for all collection, including tracing. Let H denote the absolute path of the harness above. From a scratch directory under target, use the workspace's Node 24 and CARGO_TARGET_DIR. File names below match `scripts/perf/arch17-report.py`.

```bash
for order in 'ts native wasm' 'native wasm ts' 'wasm ts native'; do
  for lane in $order; do
    node "$H" "$lane" time "$lane-${order%% *}.time"
  done
done
node "$H" wasm imports imports
napi-count node "$H" native probes stat > stat.txt
perf record -o up.data --clockid mono -e 'napi:*' -c 1 -- node "$H" native probes up
perf script -i up.data --ns -F tid,time,event > up.txt
perf record -o cpu.data -g --call-graph dwarf,4096 --clockid mono -F 3999 -e cycles:u -- node --perf-basic-prof "$H" native cpu native.cpu
for lane in wasm ts; do
  node --cpu-prof --cpu-prof-interval=60 --cpu-prof-name="$lane.cpuprofile" "$H" "$lane" cpu "$lane.cpu"
done
node --cpu-prof --cpu-prof-interval=60 --cpu-prof-name=njs.cpuprofile "$H" native cpu njs.cpu
for order in 'ts native wasm' 'native wasm ts' 'wasm ts native'; do
  for lane in $order; do
    node "$H" "$lane" context "$lane-${order%% *}.context"
  done
done
```

After collection, use `python3 "$REPORT" time context host wasm ts njs` and `perf script --no-inline -i cpu.data --ns -F tid,time,ip,sym,dso | c++filt | python3 "$REPORT" native`, where REPORT points to the Python script. Inspect stderr for losses, compare whole-process uprobes with stat, then discard raw dumps. The script joins main-thread samples to half-open monotonic intervals. Counts exclude warmups, fixture preparation and checks. Timestamped probes localize calls, while napi-count totals include process initialization. Imports are counted in a separate process by wrapping WASM imports at instantiation.

Run `node --expose-gc scripts/perf/arch17-first-session.mjs <typescript|native|wasm>` from the workspace in five fresh processes per lane with rotating lane order, also under the grant.
