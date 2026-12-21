import { vi } from 'vitest'
import { runEffects } from '../../../packages/core/src/internal/rust-host/run-engine-effects.ts'
import * as capabilities from '../../../packages/core/src/internal/rust-host/run-effect-capabilities.ts'
import { ModelRegistry } from '../../../packages/core/src/runtime/registry.ts'
import type { toolHandles } from '../../../packages/core/src/internal/rust-host/run-tool-handles.ts'

type State = Parameters<typeof capabilities.effectCapabilities>[0] & {
  leases: ReturnType<typeof toolHandles>
  pullBatch: number
  pullProgress: number | false
}

// Inspect the real capabilities passed to the host without exporting a test driver.
export function openEffects(registry = new ModelRegistry(), ...options: Parameters<typeof runEffects> extends
  [unknown, unknown, unknown, ...infer Options] ? Options : never): {
  effects: ReturnType<typeof runEffects>
  state: State
  model: State['model']
} {
  const capture = vi.spyOn(capabilities, 'effectCapabilities')
  try {
    const request = { provider: 'offline', model: 'gpt-6-luna', signal: new AbortController().signal }
    const effects = runEffects(registry, request, [], ...options)
    const state = capture.mock.calls[0]![0] as State
    return { effects, state, model: state.model }
  } finally {
    capture.mockRestore()
  }
}
