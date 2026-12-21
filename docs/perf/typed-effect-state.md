# Typed effect state

The owned task currently polls a Rust bridge and gets a typed list of effects. The executor projects each effect into a JavaScript object, reads the same fields back, and constructs the final arguments for the host. The task result similarly crosses through a temporary JavaScript completion record before final decoding.

Keep the effect enum in Rust through dispatch. Read body IDs, sleep durations and cancellation state from the enum. Materialize request and callback arguments at the host invocation and events at delivery. A typed completion discriminant selects success or failure before materializing the result. Keep the wire adapter for older runtimes and compatibility task fixtures on their existing transport.

A callback effect currently writes callback and value properties and reads them both back for each operation. The owned path removes those four property operations and the transient effect record. At most one host invocation per callback, read, fetch or sleep remains. Direct iterator delivery still has one host invocation per requested delivery. Compare tracked native and WASM operations and binding entries against the 6,000 and 1,500 gates after combining this with run-state changes.
