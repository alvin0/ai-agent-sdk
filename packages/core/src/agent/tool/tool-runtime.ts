import { getRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'

export function requireToolRuntime(): RustRuntime {
  const runtime = getRustRuntime()
  if (typeof runtime?.toolPolicy !== 'function') {
    throw new Error('The @alvin0/ai-agent-sdk-core package requires the Rust runtime for tools')
  }
  return runtime
}
