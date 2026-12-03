# Rust wire request grouping

The request serializers keep the host's normal order of property reads while they
capture content and control records. The Rust planners receive numeric tags. The
host retains payload objects and constructs the public wire objects in their
original key order. The Rust planners ship with the stream policies in the
protocol-specific WASM modules and the shared platform-specific native carriers.

| Protocol | Portable request policy | Host operations |
| --- | --- | --- |
| Chat Completions | The existing Rust message planner selects the output shape for captured groups in each message, including tool-result boundaries. | Raw tool arguments retain their original strings. Groups whose join can call a user-supplied coercion flush immediately before the next getter. [Message assembly](../packages/protocol-openai-chat-completions/src/request-messages.ts) |
| Gemini Interactions | The Rust planner selects nonempty user-input and model-output groups around control records. | The host reads discriminators at their original short-circuit points and parses tool arguments with JavaScript JSON and peer Core errors. [Serialization](../packages/protocol-gemini-interactions/src/serialize.ts) |
| OpenAI Responses | The Rust planner selects nonempty content groups at observed phase changes, standalone items, and message end. | The host tracks phase at the original accessor checkpoints and retains raw tool arguments and native replay objects. [Message assembly](../packages/protocol-responses/src/request-messages.ts) |
| Anthropic Messages | The existing Rust policy makes eager adjacent-role merge and cache placement decisions. | The array from `message.content.flatMap` can be externally reachable through `Array[Symbol.species]`. The host keeps each array and appends to it before the next message getter runs. [Serialization](../packages/protocol-anthropic-messages/src/serialize.ts) · [Packed regression](../packages/protocol-anthropic-messages/fixtures/shared/smoke.mjs) |

The strict packed consumers check scripted discriminator and phase getters,
verbatim argument replay, lone UTF-16 surrogates, Gemini error and cause identity
with the installed Core peer, terminal Responses consumption, and Anthropic's
observable array merge. The same fixtures ran against the original TypeScript
archives. They use offline request and stream data.

The hidden-globals fixture exercised the shared native typed-array boundary. The
previous helper obtained its runtime version through JavaScript's mutable
`globalThis.process` and failed when the fixture hid it. The helper now snapshots
the engine's actual typed view with its native length. That path handles shared
and detached backing stores without borrowing their memory or consulting global
JavaScript state. [Native boundary](../rust/native/src/typed_array.rs)

## Matched timing

The benchmark ran on macOS arm64 under Node 24.9.0 and used the same request
history and stream frames in each configuration. Seven rounds rotated the
archived TypeScript, W7 Native, W8 Native, W7 WASM, and W8 WASM configurations.
Each sample ran in a separate Node process and measured 10,000 operations after
100 warmups. All normalized request and ordered stream digests matched. The W8
run includes the shared typed-array boundary fix.
[Benchmark runner](../scripts/benchmark-rust-wire.mjs)

| Protocol | Request µs, archived TS / W7 Native / W8 Native / W7 WASM / W8 WASM | Stream µs, archived TS / W7 Native / W8 Native / W7 WASM / W8 WASM |
| --- | ---: | ---: |
| OpenAI Responses | 1.92 / 2.05 / 5.68 / 1.91 / 3.29 | 11.72 / 15.52 / 14.09 / 12.10 / 12.11 |
| Anthropic Messages | 2.02 / 3.66 / 3.19 / 2.09 / 2.12 | 12.75 / 16.08 / 15.10 / 12.55 / 12.91 |
| Chat Completions | 2.03 / 5.20 / 5.73 / 2.55 / 3.35 | 9.43 / 14.83 / 14.76 / 10.01 / 10.14 |
| Gemini Interactions | 2.14 / 3.00 / 5.42 / 2.28 / 3.26 | 12.03 / 18.16 / 17.84 / 12.14 / 12.09 |

Request serialization increased by 3.63 µs on Native and 1.39 µs on WASM for
Responses, by 2.42 µs and 0.98 µs for Gemini, and by 0.53 µs and 0.81 µs for Chat
Completions. This records local request serialization and stream translation.
Provider network latency and generation time were outside the measured workload.
