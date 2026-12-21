# M3c · Append compute

## Profile and declaration

The trees for 93964c03 and the accepted d0b85676 snapshot are identical. I archived the existing release carriers and core dist once. The WASM release has its name section. No companion rebuild was needed.

Before changing production code I recorded 14 fresh 10,000-row histories per fixture. Native used `perf record -e cycles:u -F 499 --call-graph dwarf,8192` and `perf script --no-inline`. WASM used `node --cpu-prof --cpu-prof-interval=100`. A separate probe used the same inputs and actual journal binding and placed consecutive clock reads around the five host phases. It opens the journal before the first row. Values are independent phase medians in ms per 10,000 after three warmups. They include timer overhead and any GC that occurred in that phase.

| Fixture | Clone + envelope | Stringify | Graph facts | Carrier | Push + freeze |
|---|---:|---:|---:|---:|---:|
| Native mixed | 80.50 | 14.84 | 14.81 | 101.78 | 4.88 |
| WASM mixed | 115.01 | 21.50 | 58.08 | 292.78 | 8.28 |
| Native text | 46.05 | 9.85 | 10.53 | 19.54 | 3.84 |
| WASM text | 44.52 | 9.52 | 10.86 | 22.10 | 3.84 |

Using M3b's TS 151.46 ms reference, Q allows 100.97 ms native or 151.46 ms WASM mixed. The measured carrier alone and the sum of host phases alone each consume those budgets. These are observed costs, not theoretical limits. WASM graph times in particular varied with memory pressure. I locked the alternative declaration of ≥30% paired mixed time reduction on each backend before implementation. Both sides need work.

### Carrier attribution

Native columns are percentages of perf stacks containing the capture path (913 mixed, 139 text). WASM columns are percentages of all V8 samples under the append loop (29,312 mixed, 8,359 text). Stacks are classified once, first by string work, then journal, validation and JSON. The JSON group combines parsing and conversion because serde frames overlap.

| Group | Native mixed | Native text | WASM mixed | WASM text |
|---|---:|---:|---:|---:|
| JSON parse, decode and typed conversion | 44.5 | 35.3 | 33.8 | 10.9 |
| Content and metadata validation | 16.9 | 6.5 | 9.8 | 0.1 |
| Journal, IDs, indexes, transaction | 27.8 | 0 | 10.3 | 0 |
| UTF-16 escape, UTF-8 and string search | 2.6 | 13.7 | 1.7 | 3.1 |
| Capture dispatch and residual | 8.2 | 44.6 | 1.5 | 4.9 |
| JS captureEntry self including packet copy | — | — | 2.9 | 5.5 |

The glue number is an upper estimate for direct JS copying inside the wrapper. WASM allocation and release also appear in Rust frames. The text path's ID and width checks inline into capture. A zero for separate journal frames does not imply free maintenance. Width uses the original packet length. There is no full-prefix scan at every write. The first mixed row expands the preceding text rows once.

On mixed WASM, malloc and free alone accounted for 17.20% and 2.20% of all append self samples. SipHash took 2.45%. Structured clone accounted for 20.87% mixed and 37.53% text. Rebuilding a tagged enum from a validated JSON tree allocated another recursive serde representation. Replacing packet copies alone could not meet the declaration.

## Two attempts

In both trials the host uses its existing proxy detector and copies plain data properties into fresh objects. It gathers freeze references, graph flags and array counts during capture. Aliases map to the same detached object. Custom accessors are left untouched until the intrinsic clone runs. Proxies, sparse arrays, nonstandard prototypes, special keys and runtimes without the detector also retain the intrinsic path. The Node numbers apply to Node running both carriers. Hosts without the detector retain the clone cost. No D1 expectations were changed.

Trial one moved fields out of parsed JSON maps, avoiding a second full tagged-enum decode, and staged one write directly. It still allocated and indexed typed records immediately. Mixed changes were −21.72% native and −10.67% WASM. Text reached 1.729× native and 1.679× WASM. The first mixed result missed the declared gain.

Trial two keeps unescaped fields borrowed during validation. Short objects are scanned as contiguous fields, avoiding a hash table at every object. The same message and outcome validators handle inline values, borrowed data and live host inputs. The Rust journal checks exact widths, sequence, required metadata and IDs before accepting an entry. On duplicate claims it rolls back only claims introduced by this write. It retains compact user text fields or an owned lossless encoded packet and byte count. First use of the typed journal expands and commits the prefix once. The host still owns the frozen public rows. It copies the known entry envelope directly in this trial.

This shifts part of the work to attachment. The direct append benchmark measures the public operation through return and excludes subsequent materialization. The expansion control below measures the trade-off.

## Paired results

Three runs of 24 adjacent pairs against 93964c03. Each reverses pair order on alternate samples, and the second run reverses load order. TS 65bdc1d is measured separately. Change is the median per-pair elapsed ratio minus one. Speed is TS median divided by candidate median. The two summaries are not algebraically interchangeable.

| Case | TS | Parent | Candidate | Paired change | Pair IQR (%) | Speed | Q |
|---|---:|---:|---:|---:|---:|---:|---|
| First native µs | 13.901 | 13.734 | 10.760 | −25.70% | −31.31 to −14.70 | 1.292× | Miss |
| First WASM µs | 13.901 | 16.397 | 12.393 | −24.08% | −30.04 to −17.05 | 1.122× | Pass |
| Text native ms | 114.721 | 81.542 | 63.749 | −23.83% | −36.17 to −17.38 | 1.800× | Pass |
| Text WASM ms | 114.721 | 86.847 | 65.271 | −23.25% | −36.70 to −18.07 | 1.758× | Pass |
| Mixed native ms | 152.893 | 205.978 | 114.205 | −43.35% | −49.42 to −40.16 | 1.339× | Miss |
| Mixed WASM ms | 152.893 | 483.747 | 135.795 | −63.68% | −74.19 to −51.17 | 1.126× | Pass |

The per-run mixed medians were −44.0%, −43.3%, −42.9% native and −65.4%, −63.7%, −61.8% WASM. Both exceed the 30% declaration. At these TS medians native mixed still needs 12.28 ms less and native first write needs 1.49 µs less. Both ordered 10,000-entry digests match M3b. N-API calls stay at 5 for one write and 79,997 for either loop. WASM imports stay at zero. These counts exclude fixture construction.

### Deferred work

A separate 24-pair diagnostic captured the binding's actual journal handle. Immediately after the mixed loop it called `historyGeneration()` to force the first typed use, then compared the entire Rust snapshot outside timing. Two warmups, alternate order, one process per backend. The snapshot SHA-256 was `d9216174e00e6c231f7ab3fb068342da93c48651dd154097e56898d943c3608d` for both builds and carriers. This isolates promotion without starting a model or invoking callbacks. Timings in ms are medians from this separate process, so use the within-process comparisons.

| Backend | Append parent → candidate | First typed use parent → candidate | Combined parent → candidate | Paired combined |
|---|---:|---:|---:|---:|
| Native | 206.801 → 112.979 | 0.005 → 55.153 | 206.806 → 169.707 | −18.11% |
| WASM | 367.706 → 115.829 | 0.653 → 83.409 | 368.279 → 199.774 | −44.91% |

The candidate trades a higher first-use cost for less work across detached writes. A caller attaching a preloaded large journal sees this latency even though the combined operation improved. The native combined result is below the 30% append-only declaration. Subsequent projection and compaction slices should account for the transition separately.

## Reproduction

Build 93964c03 and archive `packages/core/dist`, `sdk.node` and `sdk-wasm` in the P1 layout under `target/m3c/control`. Build the candidate locally. Run the paired commands from [M3b](m3b-history.md) substituting that control path. For the diagnostic repeat use load order after, before, after. Run profiles in a granted window. The checked-in runner selects the archived control for the first two modes. The original profile used the same release installed locally before candidate changes. The phase probe reproduces the M3b host operations.

```sh
python3 scripts/perf/arch17/window.py bash -ec '
  d=target/m3c
  runner=scripts/perf/m3-append-profile.mjs
  for f in mixed text; do
    perf record -e cycles:u -F 499 --call-graph dwarf,8192 -o "$d/$f.data" -- node "$runner" native "$f"
    node --cpu-prof --cpu-prof-interval=100 --cpu-prof-dir="$d" --cpu-prof-name="$f.cpuprofile" "$runner" wasm "$f"
    for b in native wasm; do node "$runner" "$b" "$f" phase; done
  done
'
python3 scripts/perf/arch17/window.py bash -ec '
  for b in native wasm; do node scripts/perf/m3-append-profile.mjs "$b" mixed expand; done
'
```

## P1 gate and load-order check

The original native agent-stream result missed the +3% ceiling. I repeated the full matrix once on unchanged artifacts, reversing which build loaded first in every process. The repeat passed all 22 comparisons. All ordered output digests matched the Arch16 references. Percentages below are medians of paired percentage changes for the initial 72, complementary 72 and all 144 observations. The repeat is diagnostic and does not replace the initial result.

| Workload | Native initial | Repeat | All | WASM initial | Repeat | All |
|---|---:|---:|---:|---:|---:|---:|
| agent-3x4 | +2.71 | −1.04 | +0.50 | −1.22 | −1.92 | −1.87 |
| agent-stream-3x4 | **+3.65** | −1.24 | +1.15 | −2.41 | −0.02 | −0.74 |
| agent-8x12 | −0.64 | −0.88 | −0.81 | +1.40 | +0.25 | +0.72 |
| history-128 | −4.45 | +0.88 | −1.62 | +2.43 | +1.50 | +2.11 |
| history-4096 | −7.43 | −9.32 | −7.84 | +1.43 | +1.46 | +1.45 |
| schema-16 | +0.15 | +0.36 | +0.26 | −0.02 | −0.22 | −0.17 |
| schema-768 | +0.14 | −0.02 | +0.03 | −0.19 | −0.22 | −0.21 |
| team-3 | +2.52 | +0.28 | +0.94 | −0.34 | +1.92 | +0.59 |
| team-3-factory | +0.08 | +0.55 | +0.17 | −0.13 | −0.35 | −0.22 |
| program-4 | +1.38 | −0.32 | +0.53 | +0.08 | −2.08 | −0.92 |
| team-12 | +0.89 | +0.17 | +0.46 | −0.02 | −0.23 | −0.14 |

Native agent-stream run medians were +2.88%, +6.82%, +2.74%, then +1.15%, −0.74%, −1.43%. The first set's pair IQR was −1.59% to +18.28%. Both load orders produced positive and negative run medians. Load order alone cannot explain this. Under the median-of-run-medians convention used by the arch lane, initial native agent-stream is +2.88%, native team-3 is +3.35% and WASM history-128 is +4.80%. The latter two fall below +3% in the repeat. Both WASM projection workloads increased in both sets. They operate on preconstructed entries without calling History.append. Keep both on the M3d watch list.

The full native suite reported 7,797 passes, four skips and the same three inherited agent, memory and tools declaration-hash failures as [M3b](m3b-history.md). All 200 core declaration files match the archived parent byte for byte. The 65bdc1d API comparison still reports the team namespace and managed board / memory exports. No surface expectations were edited. The focused native and WASM suites each passed 363 tests, including new accessor, alias, hidden key, proxy and failed-write checks. Rust tests passed (569), as did formatting, both strict Clippy checks, TypeScript, Rust boundaries and generated types.
