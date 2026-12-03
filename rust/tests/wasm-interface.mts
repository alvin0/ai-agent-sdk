import type { RustRuntime } from '../../packages/core/src/internal/rust-runtime/index.js'
import * as binding from '../../target/sdk-wasm/sdk.js'

export const wasmRuntime: RustRuntime = binding

type ExtraWasmExports = Exclude<keyof typeof binding, keyof RustRuntime | 'default' | 'initSync'>
export const wasmExportsAreDeclared: [ExtraWasmExports] extends [never] ? true : never = true
