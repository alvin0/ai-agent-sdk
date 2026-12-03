import * as binding from './sdk.js'
import module from './sandbox-sdk_bg.wasm'
import { installRustRuntime } from '../dist/internal/rust-runtime/index.js'

binding.initSync({ module })
installRustRuntime('wasm', binding, binding.wasmFinalizersAvailable)
