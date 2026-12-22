# WASM tool dispatch approved redesign

The int33d comparison missed the 1.15× tool-dispatch limit twice after wire-6d. See the wire-7 slice for both interleaved comparisons. The reviewer approved computed literals for opt-1.

## Import profile

A diagnostic run of the crossing worker grouped imports by generated function name, ignoring the build-specific hash suffix. All three builds made ten named calls for tool dispatch.

| Build | WASM imports | Descriptor value writes | Define calls |
| --- | ---: | ---: | ---: |
| int33d | 556 | 0 | 0 |
| wire-6c | 580 | 60 | 30 |
| wire-7 with wire-6d | 585 | 62 | 31 |

The extra five imports since wire-6c include one additional definition and two descriptor writes when constructing a longer array. The larger source of repeated work is the shared descriptor protocol introduced to prevent inherited setters from intercepting literal creation. It sets the value, calls the captured define function and clears the value for every field. The counts identify this overhead but do not attribute the entire timing difference to it.

## Proposed experiment

Give fresh records a bounded host operation for one through four key/value pairs. Each operation returns a new object with computed literal fields in argument order. Rust continues to choose all keys, values and omissions. This avoids one mutable descriptor and three imports per field. No dynamic source compilation, assignment, live global lookup or user callback is needed. Use the existing captured definition path for existing targets, larger records and arrays. Check carrier packaging before extending the private host interface.

Pin own properties for inherited setters, read-only keys, duplicate keys and __proto__, including nested calls. Verify both binding suites and runtime parity. Compare imports and interleaved tool dispatch against int33g, and confirm no regressions on agent-3x4. Retain the unbounded array regression tests.
