# Runtime C5

## Amdahl bound before optimization

All three fixtures leave room for 3× under the requested harness-only model. None is close to a hard harness limit. This is an optimistic ceiling. The SDK cannot actually eliminate required user-visible behavior such as immutable outputs, callback delivery and cancellation. The 2× native program goal therefore applies.

Control 2d732029, TS 65bdc1d, Linux x64, Node 24.13.0, offline P1. For each workload and lane I ran the child with P1_AGENT_ROUNDS=168, P1_AGENT_WARMUPS=24 and node --cpu-prof --cpu-prof-interval 50. That covers 2,016 measured operations plus 24 warmups and one checked operation. I used profcol.mjs for self time and minified source columns and profsum.mjs for runtime totals. Since both trees share a /tmp prefix, I also grouped the full frame URLs. The scratch analysis summed sample deltas by leaf frame, clipping each delta at 1 ms to limit scheduling stalls and dividing by 2,041. Raw totals differed by less than 0.5% for these six profiles. These are sampled elapsed µs/op including amortized startup, not release CPU measurements.

H includes P1, mock generators, tool bodies and fixture checks. S includes SDK JS and its JS dependencies. R is self time in a profiling-only forwarding wrapper around addon calls, including marshaling and the wrapper's own cost. The GC column is explicit collector samples. VM includes Node builtins, crypto, runtime, idle and unattributed work. The first native pass let V8 inline method wrappers and assigned 350 µs to the program resume caller. Disabling optimization of only the scratch method wrapper with %NeverOptimizeFunction brought that caller to 49 µs. The table uses this second pass. No profiling wrappers participate in the release gate.

| Fixture and lane | Total | H | S | R | GC | VM | TS total / H_ts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| program-4 typescript | 3343.7 | 48.6 | 2382.4 | 0.0 | 147.8 | 764.9 | 68.8 |
| program-4 native | 2869.3 | 62.0 | 1183.6 | 1012.1 | 74.0 | 537.6 | — |
| agent-stream-3x4 typescript | 17817.1 | 149.1 | 12047.6 | 0.0 | 768.2 | 4852.3 | 119.5 |
| agent-stream-3x4 native | 6854.6 | 108.7 | 2570.8 | 3049.2 | 182.6 | 943.3 | — |
| agent-3x4 typescript | 19368.0 | 93.1 | 13190.8 | 0.0 | 801.4 | 5282.8 | 208.1 |
| agent-3x4 native | 5566.9 | 80.0 | 2063.9 | 2454.2 | 171.0 | 797.9 | — |

The H estimates are small and sensitive to attribution and inlining. Native H differs by −27% to +28% from TS H. Using H_native instead gives ceilings of 53.9×, 163.9× and 242.1× in table order. If all measured native VM and GC costs also persist, TS total divided by native H + VM + GC gives 4.96×, 14.43× and 18.46×. These sensitivity checks still allow 3×. Work shared between SDKs is relevant to the practical floor even where the self frame is SDK or Node code. I kept it in its observed bucket to avoid double counting.

## Outside resume

Program-4 self µs/op from the same profiles. Entries compare the closest functions and are not all equivalent scopes. Node helper time is separate from caller self time.

| Work | TS | Native | Interpretation |
| --- | ---: | ---: | --- |
| Publication decode | — | 165.1 | TS delivers objects directly. Native parses one JSON packet per step, including public events. |
| History append | 65.5 | 17.8 | Both protect user input. TS also snapshots history (133.4). Native handles assistant journal writes in Rust. |
| Freeze traversal | 129.3 | 45.7 | Both freeze public output. TS figure combines two freeze.js functions, native is freezePacket. |
| Registry construction | 2.4 | 16.1 | Native creates route handles and reads admission state. |
| Abort controller, WebIDL and event target files | 155.1 | 146.3 | Both execute cancellation effects. File totals include unrelated web APIs. |
| randomFillSync | 151.0 | 83.9 | Both generate IDs. Native already spends less. |
| Nested call entry | — | 41.8 | Native serializes authority, arguments and a stamp, then parses the reply. TS also validates but has no binding protocol. |
| Direct turn generator | 42.1 | 23.2 | Both deliver events. Other delivery helpers are separate frames. |

The same publication decoder accounts for 701.9 µs on streaming and 383.3 µs on nonstreaming agent-3x4. Inspection of program packets showed the settlement publication has one short catalog effect and eight child span boundaries. The terminal response is already suppressed for direct turns. It would be incorrect to drop user-visible events. Removing every publication parse at zero replacement cost would save only 5.8% of native program time. Reaching 2× from the profile totals would require saving about 1,197 µs, more than the entire measured S bucket.

## Publication audit

I wrapped the native session methods in a scratch preload and measured the returned UTF-8 strings for one checked operation per lane. Each row below shows the start and six consecutive resumes, in bytes. The four nested child pairs are separate. Generated timing fields can move a few bytes.

| Operation | int26c | C5 |
| --- | --- | --- |
| program-4 | 594, 967, 1629, 241, 3034, 1426, 2765 | 594, 967, 1629, 241, 3034, 1426, 2765 |
| each child start, resume | 166, 80 | 154, 80 |
| stream turn 1 | 2570, 1926, 1305, 1305, 1305, 4421, 7280 | 2579, 1926, 1305, 1305, 1305, 4306, 7279 |
| stream turn 2 | 4567, 1926, 1305, 1305, 1306, 6040, 7283 | 3037, 1926, 1305, 1305, 1306, 4163, 7279 |
| stream turn 3 | 6331, 1927, 1306, 1306, 1306, 7803, 7282 | 3040, 1927, 1306, 1306, 1306, 4165, 7281 |
| agent turn 1 | 654, 168, 168, 168, 168, 2069, 3987 | 663, 168, 168, 168, 168, 1954, 3987 |
| agent turn 2 | 2416, 168, 168, 168, 169, 3832, 3989 | 886, 168, 168, 168, 169, 1955, 3990 |
| agent turn 3 | 4179, 169, 169, 169, 169, 5594, 3989 | 888, 169, 169, 169, 169, 1956, 3987 |

Total bytes fell from 11,640 to 11,592 for program including children, 71,105 to 60,657 for stream and 32,730 to 22,287 for agent. The 3× byte reduction was missed. For direct program turns alone, public event arrays need 9,079 of 10,656 bytes. The eight span pairs cover the root, two models, parent program and four children. Each start and end is distinct. Streaming agent events take 37,765 bytes. Even removing every other field leaves both above one third of control size with the current JSON representation. The agent's final responses alone need about 11.96 KB across three turns. No full journal snapshot was present in these ordinary publications. Catalog reads observe mutable user registrations. Rust checks exact captured bytes before decoding a repeated catalog, and session configuration is parsed on open.

The changing memory prompt previously forced a complete model history projection on every round. Rust now issues a separate prompt and authorizes immutable prefixes of 0, 1, 6, 8, 13 and 15 rows. Only 1, 5, 2, 5, 2 and 5 new journal rows cross, plus the six prompts. The host uses the session engine as the owner across turns. Edits, pairing that changes rows, checkpoints and unsuccessful delivery invalidate reuse. Encoded provider history still takes the full projection. Scratch adapter replay checked all six input arrays in both modes against control excluding generated row IDs, including frozen message and content arrays. The plain child path embeds the protected argument subtree directly, preserving decimal spelling and avoiding a second parse.

For seven captured program packets, 12 rotating blocks of 1,000 replays measured median thread CPU of 86.61 µs [77.84, 92.35] for JSON.parse plus the existing freeze, 306.13 [272.84, 356.84] for a freeze reviver and 124.93 [114.32, 140.47] for V8 binary deserialization plus freeze, excluding binary producer cost. Kept the existing JSON decoder. The event queue serializes typed frames and publication splices an encoded array without quoting it again.

## Native selection gate

A scratch P1 runner loaded both releases, alternated block order, warmed up each side 160 times per process and checked the stable output against TS outside the timed region. Each block used CLOCK_THREAD_CPUTIME_ID over 12 operations. Each row uses 6 processes × 36 pairs except plain arguments, extended to 18 × 36. The decision statistic is the median of paired percent changes, which can differ from a ratio of marginal medians. Brackets show the inclusive interquartile range. N-API calls per op come from napi-count totals for 14 minus 2 operations divided by 12. The three successive builds were measured separately. Host load varied between trials.

| Change vs preceding build | Fixture | Before µs | After µs | Paired change % | N-API before → after |
| --- | --- | ---: | ---: | ---: | ---: |
| Plain arguments | program | 3401.03 | 3413.35 | −0.31 [−6.63, 6.27] | 324 → 324 |
| Retained projection | program | 4324.67 | 4374.94 | −1.04 [−8.54, 5.52] | 324 → 324 |
| Retained projection | stream | 10019.73 | 8708.31 | −11.17 [−17.94, −1.30] | 1048 → 1048 |
| Retained projection | agent | 9047.51 | 7738.66 | −12.33 [−19.72, −5.64] | 1042 → 1042 |
| Rust receipt and writer | program | 3019.11 | 2967.87 | −0.77 [−8.79, 7.35] | 324 → 324 |
| Rust receipt and writer | stream | 10932.68 | 10480.34 | −3.58 [−11.76, 6.14] | 1048 → 1048 |
| Rust receipt and writer | agent | 7500.53 | 7246.48 | −2.46 [−11.70, 9.01] | 1042 → 1042 |

Only the agent projection effects are clear relative to the spread. Plain arguments averaged 3616.94 → 3598.04 µs. The small program changes are inconclusive even though the paired medians passed. An Object.values traversal failed the gate at +0.42% with 324 calls and was removed. The stamp experiment was stopped and removed. Registry and nested entry are below the 5% investigation threshold.

The Rust-only trial selects the typed first reply from the pending effect before parsing the envelope. Model chunks retain borrowed raw slices for exact widths. Catalog equality and the strict uncommon-reply path retain the original first reply bytes. Finishing a model now takes the inner round in place. Buffered child spans write into reusable storage capped at 64 KiB between appends, preserving admission rollback. These edits were gated together, so the data cannot separate the effects of each internal change.

## Verification and integration

Core ABI 916 changes the plain child and model projection packet shapes. The generated child facade changed only its argument type. Handwritten TS changed by −6 lines and −175 bytes, excluding generated run-child.ts (+84 bytes, unchanged line count). Session integration touches run-engine-session.ts for owner association, session/injection.rs for append-only rows, session/publication.rs for completed-session retention and session/turn_receipt.rs for receipt handling. No host executor edits.

Formatting, Rust boundaries, workspace and wasm32 Clippy with warnings denied, Cargo tests for core/native/wasm (536 passed, one ignored offline stress fixture), tsc, public types, API parity across 32 packages and P1 getter comparisons against TS passed. Each forced backend passed 136 focused tests in 25 files with two skips. The one full native suite had 7,743 passes, four skips and one timeout at the 5 s limit in tests/unit/copilot-cross-provider-errors.spec.ts:640. The same file passed all four tests in isolation with unchanged settings, 3.03 s of test time. The full run remains a failure. No full WASM, default, packed Edge or live runs.

## Release comparison

Times in ms. Median and inclusive IQR across six rotated runs. P1 used 90 warmups, nine rounds of 12 operations per process and checked output equality. Ratios use the paired per-run medians. The separate runtime row uses six rotated 200-iteration p50 measurements. Direct comparisons against archived int26c alternate first lane across six processes per backend with seven pairs each. Negative changes are faster.

| Workload | TS | Native | WASM | Native ratio | WASM ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| program-4 | 4.199 [4.179, 4.493] | 3.221 [2.708, 3.972] | 5.184 [4.397, 5.982] | 1.36× [1.29, 1.49] | 0.93× [0.74, 1.03] |
| agent-stream-3x4 | 23.469 [22.079, 24.908] | 8.942 [6.899, 10.066] | 8.469 [7.591, 12.306] | 2.69× [2.47, 3.13] | 2.71× [2.10, 2.92] |
| agent-3x4 | 23.945 [20.761, 24.983] | 5.776 [4.853, 8.084] | 7.496 [6.160, 9.218] | 4.09× [3.16, 4.94] | 3.18× [2.92, 3.70] |
| runtime p50 | 7.383 [6.962, 8.558] | 2.673 [2.644, 2.697] | 3.520 [3.450, 3.583] | 2.73× [2.69, 3.15] | 2.12× [1.94, 2.46] |

| Change against int26c | Native | WASM |
| --- | ---: | ---: |
| program-4 | -1.54% [-8.90, 7.96] | -1.36% [-10.01, 10.69] |
| agent-stream-3x4 | -7.26% [-13.05, 3.79] | 1.37% [-8.41, 8.31] |
| agent-3x4 | -9.04% [-14.76, -5.87] | -5.02% [-9.38, 5.15] |

The first comparison missed 2× native program and 3× native streaming. Nonstreaming agent exceeded 3× on both. Program WASM trailed TS even though its paired median improved slightly against int26c. Since the short WASM stream comparison showed a possible slowdown (+1.37%), I repeated all three WASM comparisons at 36 pairs per process, 216 pairs per workload, preserving lane rotation and output checks.

| Extended WASM comparison | int26c ms | C5 ms | Paired change % |
| --- | ---: | ---: | ---: |
| program-4 | 5.26 [4.51, 6.49] | 5.30 [4.62, 6.39] | -0.10 [-9.91, 13.01] |
| agent-stream-3x4 | 11.99 [10.26, 14.03] | 11.22 [9.74, 13.61] | -4.67 [-14.01, 7.82] |
| agent-3x4 | 8.44 [7.26, 10.02] | 8.17 [7.06, 9.62] | -3.14 [-15.45, 11.16] |

The extended test did not reproduce the streaming regression. All extended intervals straddle zero. The evidence supports a clear native CPU reduction on repeated agent history, with considerable uncertainty in elapsed WASM time. No claim of a program speedup beyond the paired data is warranted.
