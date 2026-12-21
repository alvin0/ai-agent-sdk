import type { RustRuntime, RustTask } from '../../packages/core/src/internal/rust-runtime/index.js'
import * as binding from '../../target/sdk-wasm/sdk.js'

export const wasmRuntime: RustRuntime = binding
export const wasmTaskFactory: RustRuntime['sseCollect'] = binding.sseCollect
export const wasmProviderHttpFactory: RustRuntime["providerHttp"] = binding.providerHttp
export type WasmTaskMethods = Pick<binding.RustTask, keyof RustTask>

type ExtraWasmExports = Exclude<keyof typeof binding, keyof RustRuntime | 'default' | 'initSync'>
export const wasmExportsAreDeclared: [ExtraWasmExports] extends [never] ? true : never = true
