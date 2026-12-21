import type { getA2ARustRuntime } from '../../packages/a2a/src/internal/rust-runtime/index.js'
import type { McpRuntime } from '../../packages/mcp/src/internal/rust-runtime/index.js'
import type { getSandboxRuntime } from '../../packages/sandbox/src/internal/rust-runtime/index.js'
import * as a2a from '../../target/sdk-wasm-a2a/sdk.js'
import * as mcp from '../../target/sdk-wasm-mcp/sdk.js'
import * as sandbox from '../../target/sdk-wasm-sandbox/sdk.js'

type A2ARuntime = NonNullable<ReturnType<typeof getA2ARustRuntime>>
type SandboxRuntime = NonNullable<ReturnType<typeof getSandboxRuntime>>

export const wasmA2A: A2ARuntime = a2a
export const wasmA2ATask: ReturnType<A2ARuntime['callHost']> = a2a.RustTask.prototype
export const wasmMcp: McpRuntime = mcp
export const wasmSandbox: SandboxRuntime = sandbox

type SetupExports = 'default' | 'initSync'
type ExtraA2A = Exclude<keyof typeof a2a, keyof A2ARuntime | 'RustTask' | SetupExports>
type ExtraMcp = Exclude<keyof typeof mcp, keyof McpRuntime | 'RustTask' | SetupExports>
type ExtraSandbox = Exclude<keyof typeof sandbox, keyof SandboxRuntime | SetupExports>
export const companionExportsAreDeclared: [ExtraA2A | ExtraMcp | ExtraSandbox] extends [never] ? true : never = true
