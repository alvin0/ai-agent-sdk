# Tool schedule state

The portable Rust schedule currently issues prepare, start, and commit effects for tool calls. Its SDK adapter stores the calls, current preparation, in-flight slots, results, and cancellation state in a JavaScript record. The adapter reads and writes that record across the binding while executing each effect. The round-one agent profile identifies host invocation and promise polling as the largest inclusive terms.

The SDK adapter will hold the schedule state in Rust-owned slots. JavaScript tool definitions, execution handles, and results remain opaque. Callbacks retain a weak reference to the Rust schedule for the life of the Rust task. The scheduler will issue one ordered commit effect for a completed segment. The ordered host implementation publishes each result, observes every slot even after a failure, and returns the summaries together. Rust selects the conclusion and totals dispatch and decline counts. Cargo hosts continue to use the same scheduling and aggregation logic through the sequential commit adapter.

Before the change, a segment of N calls requires N commit effects, each with its own host dispatch, settlement, and Rust task poll. With ordered commit it requires one commit effect and one settlement wave. Preparing tools and authorizing their launches remain sequential because a mode decision, cancellation, and hook effects can affect the next launch.

## Dense replay

The integrated large replay reached 2.53× TypeScript speed on native. The round-one WASM replay profile attributed 48.6% of workload samples to Rust replay. The existing ordered map handles sparse, repeated, and out-of-order sequence IDs. Histories with contiguous one-based IDs can instead keep each active surface slot in an indexed vector. Exact targets use direct lookup. A bounded range scan handles ordinary compactions and falls back to the ordered map if a workload would repeatedly scan broad ranges. Both routes retain original message identity and the earliest replaced slot.
