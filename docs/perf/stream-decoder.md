# Standalone provider SSE decoder

The public SSE iterator currently passes the stream through the generic effect executor. Each input chunk travels through a read callback promise and a Rust completion before the Rust parser resumes. Decoded event batches travel back through a separate emit effect and acknowledgement. The parser already owns UTF-8 tail, line, event, and limit state in Rust.

A decoder handle will own that same parser for the entire response. The host reads the stream, reports activity, and submits each nonempty byte chunk once. Each push will return a byte packet carrying a checked outcome tag, comment count, event lengths, and a single UTF-8 payload. One decode converts the payload into a JavaScript string. The host slices the string into event names and data using UTF-16 offsets. The packet preserves absent names, empty data, and BOM code points inside an event. On a parser error, the packet carries the comments encountered before the failure and the error message. It carries no events from the failed chunk. EOF uses a terminal flush on the decoder handle.

The iterator will finish delivering a chunk before requesting its successor. A comments-only chunk has no event records. Limit codes, JavaScript error identity, cancellation timeout, and iterator cleanup remain part of the contract. The request and embedding paths need separate typed descriptor work.

## Chat stream translation

The provider SSE iterator exposes chunk batches through an internal symbol. Chat Completions submits a decoded chunk in one typed call and yields the translated outputs before pulling again. Arbitrary caller-provided iterables are still translated as each event becomes available. Rust accumulates the existing translator's outputs and terminates the batch at its first error, after any chunks the consumer would have already received.

## Embedding planning

The round-one SDK groups default-estimator measurements in 128-item spans, then reads each item's captured parts through the generic JS adapter and sends the numbers via JSON. The SDK will transfer the same measurement span as a contiguous packet of little-endian u32 byte lengths. A host projection encodes captured JS strings once per span, preserving surrogate pairing across parts. Rust validates packet width and count, estimates tokens, and owns batch planning. Custom estimator calls stay lazy because they execute caller code. The Cargo host keeps its structured measurement interface.

## Provider packets into Chat Completions

The chunk-batched producer still decodes the whole packet in JavaScript, builds an array of individual event strings, and sends every string across the Chat Completions binding. Where both packages support packets, the producer can forward one byte view for the entire successful chunk. The translator validates the packet, borrows the event-data slices, and feeds its existing Rust translator in order. This removes the event strings and JavaScript array from the SDK's provider-to-protocol path. Ordinary callers can still supply their own async iterable of SSE events. Packed WASM packages may use separate linear memories, so the transport permits one byte copy into the protocol carrier per chunk.

Packet validation checks the header, declared count, checked record width, UTF-8 and UTF-16 boundaries, and exact payload length before translation. The provider handles parser faults and activity before transferring the successful packet. The translator retains the existing rule that a protocol fault follows the already translated public chunks. The private packet version describes the layout and permits independently built packages to negotiate the capability.

## Request body projection

The Chat Completions carrier serializes the Rust request value into an envelope. The host decodes the envelope to obtain a JavaScript request object. A transport that needs only a JSON payload would then serialize that object again. A typed body entry returns the exact wire JSON on success and a tagged error on failure. The transport forwards that body directly. Public functions that return a request object decode the same body once and preserve their error class, fields, and values. Both entry points use the same Rust request serializer. A builder can retain the fixed dialect while reading request-specific messages, tools, and options from one packet.

## Embedding result validation

The stress fixture returns 4,096 vectors of width 32. The current finite-value scan advances a JavaScript iterator once per scalar and reads both fields of each iterator result. That is at least 393,216 tracked trait operations for one scan, based on the fixture dimensions and the three operations in each cursor advance.

Batch validation needs to preserve count, index, value, width, and truncation precedence. The driver will capture numeric facts in typed buffers, with one submission per validation phase for caller-provided arrays. The value capture stops at the first invalid scalar and closes the iterator. This preserves adapter-defined cleanup and leaves later getters unread. Rust checks the packed facts before the driver constructs an error, and successful validation leaves the original vector arrays available for public result assembly. Already captured provider batches can submit their full set of facts together.

## Instrumented baseline for the next slice

The native decoder already copies each input chunk inside Node using one bulk typed-array operation. The stress fixture read 78 chunks and made 78 decoder calls per carrier. After reopening the decoder's packet as JavaScript strings, the Chat translator made another 78 calls and copied those strings back to Rust. Traced translator self time was 14.20 ms on native and 22.80 ms on WASM. The replacement forwards the checked packet directly and retains the existing individual-event entry point for callers supplying an ordinary async iterable.

The request stress fixture made one binding entry on each carrier and recorded zero trait operations. Its 7.48 ms native and 13.56 ms WASM traced self time included the request codec and output serialization. This workload needs a cheaper wire representation and less parsing and allocation within the call.

The largest embedding validation site accounted for 548,049 native and 716,746 WASM trait operations out of 817,968 and 1,047,150 respectively. It read provider vector values through the host once at each scalar. Count and index checks still precede value, width, and truncation checks. The new carrier accepts numeric packets for each of those phases so that custom adapter iterators keep their observable ordering. On native, Node copies a whole Float64 view into a local buffer before Rust tests the bytes for a non-finite number. Rust only borrows the local buffer. WASM uses its existing typed-array transfer.

The baseline commands and all 12 workload medians, spreads, and crossing counts are in [progress.md](progress.md).

The request trace serialized 579,852 bytes of options and parsed a 482,203-byte reply. On native, traced JavaScript encoding took 3.76 ms and decoding took 1.15 ms. The TypeScript workload's uninstrumented median was 0.348 ms. Even an instantaneous Rust codec cannot meet the target with that JSON transfer. A compact request input should carry message and block kinds, grouping, and only the fields needed by Rust policy. Existing text and schema values can remain referenced by offset until egress, where the driver materializes the single wire object. A prepared HTTP request can instead write the body directly and skip public object materialization when no transform or request logger needs it.

Index facts are captured through iterator exhaustion before the Rust index validator runs. This matches the preceding SDK implementation, including its precedence when a later iterator read throws after an invalid index has already been captured. The value and width phases stop at their first fault and close the active iterators.

## Embedding input capture

The next embedding input slice removes the generic host task that walks each input and part. The driver captures the original text references and one shape discriminant per item in source order. Rust validates the complete shape packet and returns a checked error with the first invalid item index. JavaScript constructs the adapter-facing parts once, retaining the existing freezing rules and preserving the original iterator read order. It stops capture at the first malformed shape so later custom getters are left unread. Text remains on the host while the existing Rust planner receives its measured UTF-8 widths.

Result assembly will keep adapter vector arrays as host references. The retry receipt captures indexes, values and truncation facts in one pass. The Rust batch plan chooses the final references and output order. A single host projection places the existing arrays at those positions, so dense vector data stays outside the per-field bridge.

## Native request profile and decoder

A native CPU profile sampled 350 stress serializations at 499 Hz and collected 2,284 samples without loss. V8's UTF-8 transcoder alone accounted for 6.77% of sampled cycles. Native allocator self time included 5.75% in `_int_free`, 5.18% in `_int_malloc`, and 2.97% in `malloc`. Rust's JSON string writer contributed 3.97% self time. Stack samples also reached destruction of the generic `ProtocolRequest` tree and repeated `IndexMap` operations. One binding entry therefore hides expensive argument transfer, generic input allocation, and final text encoding.

The first codec slice will deserialize only the fields used by the Chat request policy, without Serde's flattened intermediate maps. The same request projection remains responsible for grouping, reasoning replay, tool shapes, and output formatting. The JSON writer will scan ordinary bytes in groups before escaping individual special bytes. A subsequent profile will show how much of the remaining cost comes from transferring the public request and materializing its result.

## Bounded tool schemas

The tool schema snapshot must inspect own descriptors on the host. Serializing the original object would invoke application getters or conversion hooks and could erase unsupported values. The host captures one ordered byte packet of depth, count and size facts while building the frozen, lossless snapshot. Rust scans that packet once and returns the first bound violation. The host stops capturing when the next descriptor would exceed a limit. This replaces per-field calls on the tool path and preserves sparse-array, cycle, symbol, accessor and null-prototype behavior.

The descriptor walk can pass six maxima instead of appending a fact for
each node or object field. It stops at the first violation and sends that
observation with the maxima already collected so Rust can classify the
failure. A key that is comfortably within the limit uses the upper bound of
three UTF-8 bytes per UTF-16 code unit. Keys near the limit use their exact
encoded width. The frozen public tree and its final serialized byte check
stay on the same admission path.

### Compact request plan

The typed request parser can remove generic Rust allocation while leaving the two large UTF-8 transfers intact. A further change should measure a descriptor that retains application text and schema data as references. The input describes message roles, replay provenance, block kinds, property presence, and the few strings that affect policy, such as the selected model and reasoning field. A reference addresses one value in the caller's captured table. Nested tool results carry the same content tags as top-level blocks. The request builder validates ranges, reference kinds, and all counts before using them.

The shared Rust planner determines the last human turn, message flushes, assistant text and replay joins, provider image representation, tool admission, dialect fields, and object key order. A published wire node can carry a literal, a reference, or an ordered group of text references with a fixed separator. The host materializer reads the referenced values and constructs the resulting object once. It executes any caller-defined accessors during capture, before the packet enters Rust. The same plan can encode the HTTP body where request transforms do not require a JavaScript object.

Tests for the plan need mixed assistant text and tools, system-only history, images and file sources, empty and missing text, arbitrary schema keys, numeric field order, isolated UTF-16 units, and dialect fields that change key placement. Measure the typed capture, Rust planning, and materialization separately. Use the existing full-body and public-object comparisons to check both directions of compatibility.

## HTTP body serialization

The request stress fixture carries 579,852 bytes of options and returns 482,193 bytes of wire JSON. The native and WASM stage timings below are from 100 measured iterations after 10 warmups, with the pre-change ABI 118 carriers. They measure the public object serializer followed by the final HTTP stringify. Each row gives median milliseconds with p10 and p90 in brackets.

| Stage | Native | WASM |
| --- | ---: | ---: |
| Stringify request and dialect | 2.551 [2.429, 3.119] | 2.486 [2.435, 2.828] |
| Binding, including transfers and all Rust work | 6.930 [6.350, 10.202] | 6.244 [6.021, 7.605] |
| Parse the serialized body into the public object | 0.805 [0.777, 1.181] | 0.785 [0.768, 1.161] |
| Stringify the object for HTTP | 1.622 [1.567, 2.035] | 1.591 [1.554, 1.831] |

Responses, Anthropic Messages, and Gemini Interactions followed the same full request round trip. Their encoders also use a JSON replacer to recognize binary content. Their wire replies enclose successful bodies under one field. The internal body path can remove that envelope by slicing the string, while decode continues to reconstruct the existing provider error and cause on failure. Chat Completions already returns an unenveloped body from its binding.

The serializer carries a private, symbol-keyed body function. Provider-http preserves that capability on captured serializers and uses it for configured adapters when request body overrides, transforms, and request observation are absent. The ordinary serializer remains available to public callers, custom protocols, and routes that need a JavaScript object. The transport still checks the existing request byte limit. On a direct dispatch, fetch receives the same string the serializer produced.

A separate native Rust timing fixture splits parse and ingress conversion, projection, write, and destruction using the same stress inputs. The JavaScript binding interval also includes the host copies. Report those measurements together without assigning the entire binding interval to the Rust writer.

### Rust-owned transcript on HTTP model requests

A Rust-owned session can publish its model effect as a compact step header followed by the serialized message array. Only configured HTTP registrations qualify for this packet. The driver decodes the same public messages for the model adapter and records their original serialized form by array identity. The body's protocol encoder reads those bytes for that exact frozen array and serializes the remaining request fields separately. A registry or adapter projection that replaces the messages takes the ordinary encoding path. Core holds the identity map privately so request objects supplied by callers cannot substitute an unrelated encoded transcript.

The header keeps the model effect ID and kind, and the message packet keeps the complete transcript including provider replay data. Checkpoint callbacks receive the same frozen messages they currently receive. Team and custom model adapters keep their existing step format. Model metadata, adapter defaults, credentials, request transforms and fetch stay on their existing effect paths.

Runtime-defined adapters apply a separate object limit before dispatch. Their marked body callback checks the same byte, depth, node, key and container bounds with a Serde visitor that keeps only counters. When the portable checker cannot certify the packet, the compatibility validator reconstructs the existing error and cause from its public JSON object. Copilot's dual protocol attaches a raw serializer only when both child protocols supply one, and uses the same route and dialect selection for both serializer entry points.

### Native Rust phase replay

The corrected borrowed request writer passed the portable-body comparison. In the release timing fixture, 100 measured stress requests after 15 warmups spent 1.981 ms [1.915, 2.485] parsing and converting the input, 0.238 ms [0.224, 0.418] projecting the request, 0.420 ms [0.393, 0.605] writing the body, and 0.632 ms [0.595, 1.121] releasing the ingress allocations. The median parsing and conversion time was 4.7 times the median writer time. These intervals execute inside Rust with the same offline request bytes used by the JavaScript A/B runner.


### Fused byte-stream decoder

The decoded-packet handoff still enters the carrier twice per read and
builds a byte packet that the next carrier immediately unpacks. A combined
decoder can retain the parser and protocol translator together. The
provider's reader passes one byte chunk to it, receives the comment count
and the translated output, and handles activity, error mapping and cleanup
through the existing host capabilities. The translator can read the parser's
event slices directly, including on EOF, with no intermediate packet.

The standalone SSE iterator still publishes its existing events when callers
consume them directly. An ordinary custom event iterable uses the existing
translation entry. For the combined path, parser errors suppress the failed
chunk's events and retain its comment activity. Protocol errors follow the
translated chunks already produced from the same read. Both kinds of error
stop reads and preserve the original cancellation ordering.
