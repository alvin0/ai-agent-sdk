import type { RustRuntime, RustTask } from '../../packages/core/src/internal/rust-runtime/index.js'
import * as binding from '../../target/sdk-wasm/sdk.js'

export const wasmRuntime: RustRuntime = binding
export const wasmTaskFactory: RustRuntime['sseCollect'] = binding.sseCollect
export const wasmProviderHttpFactory: RustRuntime["providerHttp"] = binding.providerHttp
export type WasmTaskMethods = Pick<binding.RustTask, keyof RustTask>

type ExtraWasmExports = Exclude<keyof typeof binding, keyof RustRuntime | 'default' | 'initSync'>
// Rust flows with one reader in rust-host. That module declares the shape it needs next to the call.
type HostExports =
  | 'AgentRunEngine' | 'AgentSessionEngine' | 'DetachedAroundEngine' | 'NamedRegistryRoutes' | 'ProgramQuestionHandle'
  | 'ProviderSseDecoder' | 'RunArgumentLeases' | 'RunEventsHandle' | 'RunHistoryHandle' | 'RunMemoryHandle'
  | 'TeamMemberSession' | 'TeamResultClaims' | 'TeamSessionEngine' | 'agentJsBridge' | 'callConfigProjection'
  | 'deepToolSchema' | 'planTeamCloseDefault' | 'preparedToolDispatch' | 'providerSseChunk' | 'toolRegistryBatch'
  | 'transportAttempt' | 'userInputToolSchema'
export const wasmExportsAreDeclared: [Exclude<ExtraWasmExports, HostExports>] extends [never] ? true : never = true
export const hostExportsExist: [Exclude<HostExports, ExtraWasmExports>] extends [never] ? true : never = true
