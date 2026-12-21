// A2A tests mix package entry points and unbundled transport adapters.
import '../../../packages/a2a/dist-node/index.mjs'
import * as a2aDist from '../../../packages/a2a/dist/internal/rust-runtime/index.mjs'
import * as a2aSource from '../../../packages/a2a/src/internal/rust-runtime/index.ts'

const a2aBackend = a2aDist.rustRuntimeBackend()
if (a2aBackend === undefined || !a2aSource.installRustRuntime(a2aBackend, a2aDist.getA2ARustRuntime())) {
  throw new Error('The A2A tests require built Rust artifacts.')
}
