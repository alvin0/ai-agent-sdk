# A Rust-owned provider request generation

**Decision requested.** Open a separate milestone for a vertical slice through the built-in Copilot chat and Responses paths, including the built-in retry wrapper. Keep Fetch on both backends. No implementation change to the request path is part of S-e.

## Why change the owner?

[M2 attribution](../perf/m2-provider-profile.md) found that preparation, admission, publication and driver plumbing together accounted for 775 of 1,464 P23 native samples and 472 of 896 P41 samples. Those buckets include necessary work. [M2 attempt two](../perf/progress.md#m2--prepared-provider-operation) reused admission across retries but still created 96 native functions and 30 promises per P23 logical request. P41 has no second dispatch to accelerate. Even eliminating all 61 ms of setup would leave most of the 1,268 vs 536 ms P23 native wall gap.

Make the **logical request** the unit of execution. Today a prepared HTTP attempt can finish inside Rust while the outer retry, stream and accounting drivers still exchange JS objects. Instead, the consumer's first demand starts one Rust future. It owns the credential lease, selected route, request limits, encoded bytes, current attempt, decoder, pending events, usage coverage and terminal result. No driver calls another driver through its TS facade. No internal observer or retry task needs a JS promise.

1. Capture the public call once. Move typed plain data into core, retaining only host capability references for credentials, custom fetch, signals, opaque errors, observers and other user callbacks. A generation owns one immutable snapshot. Validate before effects. Resolve credentials through the existing single-flight cache and respect revision conflicts. Derive the endpoint, headers and body in Rust. Retain the exact body bytes across eligible retries. A genuinely new request from middleware starts a new generation.
2. Poll the generation synchronously until it needs an effect or has public output. The existing direct executor calls a typed Fetch function with the original receiver, URL, init and signal. Its completion supplies status, ordered header facts and a reader handle. Keep HTTP errors as responses until the classifier sees bounded detail. Call the portable codec directly, without admitting the body or transferring JSON back through a companion. Preserve custom protocols and decorated adapters through the existing public path when direct execution would bypass a callback.
3. Drain already decoded events before requesting another chunk. At most one read can be outstanding. Parse bytes incrementally, including split UTF-8 and SSE delimiters. Bound the retained chunk, partial frame and output queue. Yield one public item per pull, building its object only at delivery. Record internal attempt evidence, sequence numbers, usage and terminal state in Rust. Invoke real observers at the original visibility points. A single timer handles each actual backoff. Never retry after the existing publication boundary.
4. On return, abort, callback failure or EOF, settle once, cancel or release the reader as required, retire the generation and drop its references. Correlate completions with generation and attempt. Ignore stale completions after cancellation without suppressing required teardown. Preserve the original thrown value through an opaque reference.

## Crossing budget and predicted return

Count a logical round trip as one host call and its completion. Report binding entries, N-API calls and WASM imports separately. Per logical request budget **1 + F + R + U + T + H** round trips, plus public iterator demand after the first pull. The one is admission with first demand. F counts all fetches including exchange and discovery, R demanded reads including EOF, U actual user callbacks including store and observer calls, T real waits and H remaining host effects such as entropy, clock, signal lifetime and reader teardown. For a single model fetch, one data read and EOF, that is four including admission before U, T, H and further public pulls. Internal retries, classification, receipts, event accounting and codec transitions each add zero.

| M2 evidence per logical request | P23 | P41 message |
|---|---:|---:|
| Model fetches, unchanged | 416 / 201 | 196 / 196 |
| Native / WASM binding entries, including setup | 25.2 / 26.8 | 32.8 / 33.8 |
| N-API calls / WASM imports | 5,985 / 4,718 | 3,444 / 2,804 |
| First prototype budget for N-API / imports | ≤2,993 / 2,359 | ≤1,722 / 1,402 |

Measure F through H and pulls on the same deterministic fixtures before comparing. The model fetch count alone cannot predict user callbacks or chunk boundaries. Expect **15–25% less whole-body CPU** if direct ownership eliminates 30–50% of the roughly half of samples in the four buckets above. This is a hypothesis from native stacks, with lower confidence on WASM. It would still leave a D3 defect. Establish a new parent profile before implementation.

## Risks and exit

D1 permits a single snapshot of plain options. It still requires identical request bytes, error classes, messages, identity of user errors, callback arguments, count and order, and event streams. Compare those transcripts under scripted clock and entropy, concurrent credential refresh, abort during each effect, slow readers, early return, observer reentry, malformed frames, 400s and partial usage. Exercise mixed packages, custom Fetch and Edge. Do not retain secrets in diagnostics.

Gate the first vertical slice on both retrying P23 and non-retrying P41, with P4 and P51 dispatch/ledger controls. Require ≥15% lower paired body CPU, the crossing budget, unchanged output and no wall or cold regression above 3%. Use ten rotating quiet-window pairs, record the eligible fraction, allocations, peak RSS and WASM linear memory, and repeat P1 at 3 × 24. Stop after two misses. Reject any result that gets faster by reading ahead, delaying callbacks or shifting work into setup.
