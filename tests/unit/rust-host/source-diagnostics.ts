import { getProviderSelection } from "../../../packages/core/dist/internal/rust-runtime/index.js"
import { installRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

// The packaged runtime shares the binding and may have installed minified
// expressions. Preserve the actual capability flags and native encoder.
export function sourceDiagnostics() {
  const selection = getProviderSelection()!
  const { backend, binding, encodeNativeContext } = selection
  const canFinalizeWasm = Reflect.get(selection, "canFinalizeWasm") as boolean
  installRustRuntime(backend, binding, canFinalizeWasm, encodeNativeContext)
}
