import { vi } from 'vitest'
import { runEffects } from '../../../packages/core/src/internal/rust-host/run-engine-effects.ts'
import type { effectCapabilities } from '../../../packages/core/src/internal/rust-host/run-effect-capabilities.ts'
import * as binding from '../../../packages/core/src/internal/rust-host/run-effect-binding.ts'
import { ModelRegistry } from '../../../packages/core/src/runtime/registry.ts'
import type { toolHandles } from '../../../packages/core/src/internal/rust-host/run-tool-handles.ts'

type State = Parameters<typeof effectCapabilities>[0] & {
  leases: ReturnType<typeof toolHandles>
  pullBatch: number
  pullProgress: number | false
}

// Rust keeps the state of a run in the record that opens it. Inspect that record.
export function openEffects(registry = new ModelRegistry(), ...options: Parameters<typeof runEffects> extends
  [unknown, unknown, unknown, ...infer Options] ? Options : never): {
  effects: ReturnType<typeof runEffects>
  state: State
  model: State['model']
} {
  const capture = vi.spyOn(binding, 'effectReceipt')
  try {
    const request = { provider: 'offline', model: 'gpt-6-luna', signal: new AbortController().signal }
    const effects = runEffects(registry, request, [], ...options)
    const state = capture.mock.calls.find(([name]) => name === 'bindEffects')![1] as State
    return { effects, state, model: state.model }
  } finally {
    capture.mockRestore()
  }
}
