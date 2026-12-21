# HTTP model effects

The request-session replay sends the same three request bodies through the baseline and the candidate. On the repeat, native took 23.475 ms versus 15.864 ms in TypeScript for the typical workload, and 37.027 ms versus 34.265 ms for the stress workload. The archived diagnostics record 16,653 native and 19,612 WASM trait operations in the typical workload. The stateless request-body workload has one binding entry and no trait operations, so it measures a separate cost.

## Current flow

The owned run sends a model effect to the driver. The driver can invoke a directly registered adapter with the base resolution and retry behavior. The built-in HTTP adapter supplies its own preparation, model catalog, and retry policy, so it enters the registry model-call executor. That executor manages attempts, usage, observations and iterator state through JavaScript objects. The provider adapter then prepares the connection and starts HTTP transport. The built-in serializer sends the body string through fetch and the Rust wire codec admits the response frames.

## Proposed flow

Retain the prepared route, attempt sequence, retry state, usage counters, and report fields in a Rust model-call handle. A start effect requests the route's adapter and its prepared capability. The host resolves that capability once and returns the normalized model facts and an opaque capability ID. Rust retains the facts for the call. Its attempt effect identifies the prepared capability and carries the complete request descriptor. The host uses that capability to read the model stream or run the built-in transport.

A read receipt contains decoded chunks, or the checked transport slice for a built-in byte stream, together with attempt boundary facts. Rust reduces each batch once. It returns any retry wait, cancellation, provider observation, or terminal report in the same publication. The host only performs the wait, I/O or callback named by the publication. A third-party adapter still receives the same request and invocation context. Middleware and user observers retain their original ordering and error ownership.

The original route remains bound for the lifetime of a prepared call, even if registration changes later. Retry admission retains provider delay semantics and partial-output eligibility. Cancellation closes the current iterator before completing the report. Attempt errors retain the original thrown value as an opaque capability. Usage progress remains visible in order and the terminal report uses the same authoritative or estimated counters. A configured audit checkpoint completes before protected dispatch.

The first comparison should use the existing request-session workloads with the new path explicitly selected. Keep byte equality for every fetch body. In addition to the timings and crossing counts, compare the adapter call order, retries, attempt report fields, and cancellation cases before promoting the route.


## Borrow the owned message view

The serializers can accept the same projected message slice used for the model
effect. The existing public serializer passes the request's message slice to
that implementation. A prepared built-in model effect passes its transcript
slice and the smaller resolved descriptor. The codec reads messages directly,
including reasoning replay markers and provider state. The result uses the
existing key ordering, numeric rendering, and surrogate escaping.

Select this path only after the adapter has resolved the effective model and
dialect and Rust has applied the corresponding input policy. A user request
override, middleware or logging callback can still require the public request
or the readable body. Materialize those values at the requested capability.
Test exact fetch body bytes and codec error evidence, including Gemini's
syntax error diagnostic, across both carriers and all enabled built-in codecs.
