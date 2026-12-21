# Arch18 PR0 • Provider and MCP release baseline

This records the [Arch16 provider workloads](arch16-provider-inventory.md#arch16-release-baseline) on the implementation parent `e433736b` against TS `65bdc1d`. It does not backdate results to the original functional preflight. The offline inputs use the same scripted exchanges, assertions and in-memory MCP peer in all lanes. No outbound provider traffic.

## Reproduction

Node 24.13.0, Linux x64 glibc. Use built package exports, release native carrier and staged wasm-release modules under the same SDK root. I used the isolated release distributions verified for the packed gate (`SDK_ROOT=/tmp/w53/repo`, `CARGO_TARGET_DIR=target`). Native, core WASM, Chat, Responses and MCP WASM binary SHA-256 prefixes were respectively `969e81b57a43`, `403fccacaf59`, `6bcbc5cb44de`, `c5c4107a76b6` and `a281ce9905f6`. TS_ROOT defaults to the built /tmp/sdk-baseline-65bdc1d archive.

Run from the repo root. Use a new results directory. The time coordinator creates the exclusive perf-wire request and waits for the reviewer's grant, verifies ownership across each child, then removes its request on exit. Only the reviewer grants a window.

```sh
dir=$(mktemp -d)
driver=scripts/perf/arch18-provider
node "$driver/run.mjs" check "$dir"
node "$driver/run.mjs" time "$dir" /tmp/claude-0/s/208457560084/scratchpad
node "$driver/report.mjs" "$dir"
```

The loader routes SDK imports to each lane's dist and verifies the Rust runtime selection for core and the relevant companions. It uses the Copilot attempts, adapter headers and cross-provider errors unit specs, replacing suite registration with direct calls to six complete assertion bodies. P51 dispatch runs 110 seeds, ledger 100, P23 100 and P1 origin and cleartext 100 each. P41 message runs both providers on 98 matched situations, excluding the two editor signatures. P41 includes the reference provider in all columns. P1 here means Copilot origin policy.

## Untimed checks

The audit counts model sends at the fixture fetch spies, excluding credential exchange and catalog traffic. It counts encodes at TS prepareWireBody or Rust chatSlots and responsesSerialize, and admission strings at the model-stream capture JSON site. These are call-site counts, not counts of every internal serde pass. TS has no Rust binding entries or Rust HTTP admission strings. Entries count calls to installed exports, constructors and configurable prototype methods once per invocation, excluding imports, indirect callbacks and module installation. They include setup inside each property. The binding wrappers and source probes are absent in the timed processes.

MCP entries cover one checked refresh plus three or forty calls. Preparation and disposal are outside this count. The preflight checks every name and reply against the peer and compares output digests across backends, including the single catalog revision change. Model traffic counters are inapplicable to MCP.

| Case | Encodes | Model sends | Admissions per Rust lane | Native entries | WASM entries |
|---|---|---|---|---|---|
| P51 dispatch | 110 | 263 | 263 | 8661 | 8835 |
| P51 ledger | 301 | 767 | 767 | 17579 | 18093 |
| P1 origin | 200 | 200 | 200 | 4900 | 5000 |
| P1 cleartext | 200 | 100 | 200 | 6608 | 6708 |
| P23 | 201 | 416 | 416 | 5665 | 5980 |
| P41 message | 196 | 196 | 196 | 7007 | 7203 |
| MCP warm 12 | 0 | 0 | 0 | 22 | 22 |
| MCP cold 12 | 0 | 0 | 0 | 22 | 22 |
| MCP warm 160 | 0 | 0 | 0 | 170 | 170 |
| MCP cold 160 | 0 | 0 | 0 | 170 | 170 |

P23 still encodes once for each of 201 generations but serializes admission on all 416 sends. P1 cleartext includes 100 refusals and 100 successful explicit opt-ins. No refused origin received a request. Admission therefore cannot serve as a proxy for dispatch.

## Paired method

Ten rounds, fresh child per group and lane, serial execution, five comparisons in each direction for each pair of backends. Rotate the provider starting property. Measure the whole assertion body including setup and teardown, excluding imports. The unchanged P3 MCP fixture runs warm and cold for each size. Warm keeps the connection. Cold creates a new server, client and revision for each sample. Alternate the direct peer before and after the SDK, outside the SDK interval. The MCP clock encloses job.run including refresh, names, replies and revision assertions, excluding preparation, close and peer equality checks. Use the median of 15 samples after five warmups per round. No forced collection or added yields.

Wall is performance.now elapsed time. CPU is process.threadCpuUsage user plus system on the calling thread, excluding other threads. Report median milliseconds over ten rounds and median paired TS/backend ratios. Above 1 means faster than TS. The 90% percentile intervals resample whole paired rounds 10,000 times with a fixed seed. Do not apply the +3% parent regression gate to a TS comparison. Pair PR1 directly against this implementation in the same window.

## Results

The reviewer granted the window at 07:37:40 UTC on 18 December 2026 with the main gate, arch and runtime units frozen. All 60 serial timing children completed by 07:42:27 UTC. All 20 group comparisons passed, with no discarded rounds. The separate six-process counter run also passed. Each backend contributed 60 timed property bodies and 600 measured MCP samples. MCP numbers are per refresh-and-call operation. Property numbers are per full seed loop.

| Case | Clock | TS ms | Native ms | WASM ms | TS/native [90% CI] | TS/WASM [90% CI] |
|---|---|---|---|---|---|---|
| P51 dispatch | wall | 478.275 | 1121.272 | 1088.386 | 0.425 [0.421, 0.433] | 0.435 [0.424, 0.440] |
| P51 dispatch | cpu | 324.363 | 968.599 | 932.154 | 0.334 [0.326, 0.349] | 0.337 [0.331, 0.349] |
| P51 ledger | wall | 1161.648 | 2878.630 | 2660.201 | 0.404 [0.396, 0.416] | 0.441 [0.432, 0.449] |
| P51 ledger | cpu | 687.640 | 2415.012 | 2183.528 | 0.284 [0.274, 0.298] | 0.324 [0.310, 0.329] |
| P1 origin | wall | 246.482 | 704.476 | 685.694 | 0.349 [0.321, 0.357] | 0.358 [0.343, 0.367] |
| P1 origin | cpu | 246.070 | 704.340 | 685.452 | 0.349 [0.322, 0.357] | 0.358 [0.344, 0.367] |
| P1 cleartext | wall | 225.230 | 723.710 | 657.159 | 0.316 [0.290, 0.385] | 0.337 [0.314, 0.351] |
| P1 cleartext | cpu | 225.279 | 724.234 | 656.512 | 0.316 [0.289, 0.384] | 0.337 [0.314, 0.349] |
| P23 | wall | 563.489 | 1298.830 | 1255.430 | 0.429 [0.389, 0.486] | 0.435 [0.417, 0.467] |
| P23 | cpu | 342.656 | 1085.043 | 1043.221 | 0.315 [0.273, 0.377] | 0.320 [0.301, 0.358] |
| P41 message | wall | 151.344 | 540.899 | 582.543 | 0.282 [0.256, 0.300] | 0.240 [0.234, 0.273] |
| P41 message | cpu | 151.476 | 540.842 | 582.099 | 0.282 [0.255, 0.300] | 0.240 [0.234, 0.273] |
| MCP warm 12 | wall | 1.663 | 2.006 | 2.320 | 0.822 [0.775, 0.873] | 0.732 [0.680, 0.751] |
| MCP warm 12 | cpu | 1.999 | 2.000 | 2.003 | 1.000 [0.999, 1.000] | 0.998 [0.666, 0.999] |
| MCP cold 12 | wall | 1.374 | 1.684 | 2.286 | 0.806 [0.788, 0.846] | 0.610 [0.552, 0.633] |
| MCP cold 12 | cpu | 1.767 | 2.000 | 2.002 | 0.883 [0.501, 0.999] | 0.717 [0.500, 0.997] |
| MCP warm 160 | wall | 8.667 | 9.488 | 11.001 | 0.904 [0.880, 0.939] | 0.816 [0.743, 0.836] |
| MCP warm 160 | cpu | 8.996 | 9.997 | 10.999 | 0.899 [0.889, 0.909] | 0.800 [0.750, 0.858] |
| MCP cold 160 | wall | 7.733 | 7.747 | 8.084 | 0.997 [0.981, 1.014] | 0.960 [0.936, 0.979] |
| MCP cold 160 | cpu | 8.002 | 8.002 | 8.003 | 1.000 [1.000, 1.000] | 1.000 [0.889, 1.000] |

### Interpretation for PR1

* P23 used 1,299 / 1,255 ms native / WASM versus 563 ms TS. The corresponding thread CPU gaps were about 742 / 701 ms over 100 seeds. Most of the aggregate gap is visible as active work. These measurements cannot isolate adapter construction. Compare fresh adapter and store microbenchmarks separately as specified in [Arch17](arch17-setup-profile.md).
* P41 message had the weakest paired wall ratios at 0.282× / 0.240×. This includes the reference provider. P51 ledger had the largest absolute wall gap at about 1.72 / 1.50 seconds over 100 seeds. Neither result justifies attributing all of that cost to Copilot setup.
* Native MCP cold 160 was close to TS with a wall interval spanning parity. Short thread CPU samples clustered at integer milliseconds, particularly MCP 12. A rounded 1.000 interval cannot establish identical CPU consumption. Use paired wall results and longer accumulated CPU windows before drawing small-effect conclusions. Cold and warm differ in connection lifetime, sequence and warmup history. Compare each to its matching control.
