# Host effect execution

The shared executor drives a Rust-owned BridgeTask using a JavaScript handle. A poll returns a list of operations. For a wave of N completed effects, the executor currently calls N completion methods and then calls poll again. The executor also creates a local Rust future and two JavaScript promise reactions per awaited host operation. The round-one WASM agent and team profile put 85.8% of sampled stacks under promise polling and 78.1% under host invocation, with overlap. The companion native profile attributed 18.2% of inclusive time to napi_call_function.

## M1 transport

The native and WASM RustTask classes expose advance(replies, directEmit). It applies a wave of completed effects in order and polls the task in the same call. A wave containing one reply uses the positional advanceOne method to avoid allocating a batch array. The reply batch uses triples of effect ID, reply kind, and payload. Rust decodes the reply kind to an enum with JSON, bytes, failure, and unit variants. The batch is decoded before any reply is applied. Unit completions carry no JSON, and byte completions carry typed arrays. JSON-valued effects retain the existing serialization semantics for this step, including toJSON hooks, omission, and UTF-16 handling.

The host executor collects settlements before the next drive turn, including acknowledgements from the streaming iterator. Cancellation checks still precede acceptance of late completions. Each ready wave uses one advance call for N completions and the next poll. Effects with dependent settlements still need distinct waves. Legacy task objects implementing the original methods remain supported at the host adapter for existing internal callers and test doubles.

## Follow-on work

M2 moves turn, tool, and team state into Rust-owned handles. The intended step API takes a batch of model results, tool results, and hook decisions and yields either completion or ordered provider, tool, and observation effects. Only host capabilities are performed outside the state machine.

M3 moves decoder state behind native and WASM handles with a chunk push and a terminal flush. Each method returns a batch of events. Request and embedding inputs should be admitted as complete descriptors, with typed byte and vector buffers where available.

M4 applies the same ownership and batching rules to companion catalogs, requests, and journal writes. Existing error identity, backpressure, and capability lifetimes are compatibility requirements throughout.
