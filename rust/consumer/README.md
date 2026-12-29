# A Rust application using the agent SDK

This Cargo workspace uses the public API of `ai-agent-sdk`. It has its own lockfile.
The providers in the tests produce typed chunks locally. No key or network service is needed.

From the repository root, run `bash scripts/check-rust-standalone.sh` to test with a restricted
PATH and inspect the normal dependency graph. To run a single scenario with Cargo, use
`cargo test --manifest-path rust/consumer/Cargo.toml --test scenarios token_budget`.

* `tests/agent.rs` builds an agent, runs it on Tokio, reads its stream and registers a weather tool.
* `tests/ports.rs` implements the model and tool traits and supplies deterministic time and IDs.
* `tests/scenarios.rs` exercises parallel and exclusive calls, budgets, deadlines and reuse.
* `tests/resume.rs` and `tests/deadlines.rs` check interrupted reads, cancellation and unwinding.
* `tests/retry.rs` checks the error handler, cancellation during its wait and usage across attempts.
* `tests/snapshot.rs` saves a settled session with `Session::snapshot`, serializes the result,
  and restores it with `SessionBuilder::restore` using a newly bound provider. History and task
  memory travel with the snapshot. The host must supply its tools and provider again.
* `tests/parity.json` contains observations from the 0.1.19 TypeScript mock adapter. Both the
  consumer and `tests/unit/rust-host/rust-standalone.spec.ts` in the repository read it.
  The fixture checks requests, public event order, accounting and the outcome. After interruption,
  the next model request also checks the history that survived.

## Measuring a local run

Run `cargo bench --locked --manifest-path rust/consumer/Cargo.toml --bench product` for all six
shapes, or append `-- one-tool` for one. The benchmark runs each shape in a fresh process.
Its current-thread Tokio runtime measures the session, mock provider, tools and reader together.
The allocator counters are enabled only in the benchmark executable. A model reading a 600-delta
response yields to the runtime for every delta.

The output is JSON Lines. Each sample contains CPU and elapsed microseconds per operation and the
total allocations, reallocations and allocated bytes in that batch. Divide the batch counters by
`batch` for per-operation values. `peakKiB` is the Linux process high-water resident set, including
warmup. On systems without that measurement the field is null. Treat the timings as a baseline
for this application on the measured machine. The allocator itself contributes overhead.
