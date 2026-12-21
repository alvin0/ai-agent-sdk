import { sessionConfig } from "../../../packages/core/src/internal/rust-host/run-configuration.ts"
import { sessionProfile } from "../../../packages/core/src/internal/rust-host/session-bindings.ts"
import { expect, it } from 'vitest'
import { resolveSessionCall } from '../../../packages/core/src/internal/rust-host/run-session-call-config.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

type Definition = Parameters<typeof resolveSessionCall>[0]
function failure(call: () => unknown) {
  try { call() } catch (error) {
    const { name, message, code } = error as Error & { code?: string }
    return { name, message, code }
  }
  throw Error('Expected argument conversion to fail')
}

it.each(['provider', 'model'])('preserves the installed carrier error for a null %s', field => {
  const binding = requireRustRuntime() as unknown as { callConfigProjection(p: unknown, m: unknown, request: string): number }
  const base = { provider: 'local', model: 'fixture', [field]: null }
  const expected = failure(() => binding.callConfigProjection(base.provider, base.model, '{}'))
  expect(failure(() => resolveSessionCall(base as unknown as Definition, undefined))).toEqual(expected)
})

it('reads reasoningEffort on a null runtime before reading the invocation', () => {
  const definition = { provider: 'local', model: 'fixture' } as Definition
  const invocation = { get model(): never { throw Error('unexpected model read') } }
  expect(() => resolveSessionCall(definition, null as never, invocation)).toThrow(/reasoningEffort/)
})

it('projects only the named execution fields into session config', () => {
  const owner = {
    options: { tools: [] }, runtimeLimits: {}, contextSections: [],
    definition: {
      provider: 'local', model: 'fixture', mode: 'basic', id: 'profile', instructions: '',
      skills: [], nativeTools: [], maxTurns: 3, maxToolCalls: 'auto', compaction: false,
    },
  } as unknown as Parameters<typeof sessionConfig>[0]
  const { execution } = sessionProfile(owner)
  Object.defineProperty(execution, 'extra', {
    enumerable: true,
    get() { throw Error('unexpected execution field read') },
  })
  const config = sessionConfig(owner, [], () => undefined, () => undefined, () => undefined)
  expect(config.maxTurns).toBe(execution.maxTurns)
  expect(config).not.toHaveProperty('extra')
  expect(config).not.toHaveProperty('modelTimeout')
})
