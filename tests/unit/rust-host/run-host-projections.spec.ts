import { expect, it } from 'vitest'
import { sessionRequest, toolSchema, turnRequest } from '../../../packages/core/src/internal/rust-host/run-request.ts'
import { hookExpired, pipelineTeardown } from '../../../packages/core/src/internal/rust-host/run-settlement.ts'

it('keeps the distinct session and direct-turn request read orders and omission rules', () => {
  const reads: PropertyKey[] = []
  const signal = new AbortController().signal
  const options = new Proxy({
    config: {}, toolChoice: 'none', imagePolicy: 'strict',
    outputFormat: { type: 'text' },
  }, {
    get(target, key, receiver) {
      reads.push(key)
      return Reflect.get(target, key, receiver)
    },
  })
  const session = sessionRequest(
    options as unknown as Parameters<typeof sessionRequest>[0],
    options as unknown as Parameters<typeof sessionRequest>[1],
    {} as Parameters<typeof sessionRequest>[2], undefined, undefined, undefined, signal,
  )
  expect(reads.splice(0)).toEqual(['toolChoice', 'toolChoice', 'imagePolicy', 'imagePolicy', 'documentPolicy'])
  expect(Object.keys(session)).toEqual(['toolChoice', 'imagePolicy', 'signal'])
  const turn = turnRequest(options as unknown as Parameters<typeof turnRequest>[0], '', undefined, signal)
  // Each model setting of `config` is one read.
  expect(reads.filter((key, i) => key !== reads[i - 1] || key !== 'config')).toEqual(['config', 'toolChoice', 'toolChoice', 'outputFormat', 'outputFormat', 'imagePolicy', 'imagePolicy', 'documentPolicy'])
  expect(Object.keys(turn)).toEqual(['provider', 'model', 'system', 'toolChoice', 'outputFormat', 'imagePolicy', 'signal'])
  expect(turn.outputFormat).toBe(options.outputFormat)
  expect(turn.signal).toBe(signal)
})

it('reads only the three schema fields and retains parameter identity', () => {
  const parameters = {}
  const source = { name: 'x', description: 'lookup', parameters, get execute(): never { throw Error('unexpected callback read') } }
  const projected = toolSchema(source as unknown as Parameters<typeof toolSchema>[0])
  expect(Object.keys(projected)).toEqual(['name', 'description', 'parameters'])
  expect(projected.parameters).toBe(parameters)
})

it('keeps the clock, operation name, cause and exception code in deadline failures', () => {
  const cause = new Error('cancelled')
  for (const [error, subject] of [
    [pipelineTeardown(13, cause), 'tool pipeline'],
  ] as const) {
    expect(error.code).toBe('TOOL_TEARDOWN_TIMEOUT')
    expect(error.cause).toBe(cause)
    expect(error.message).toBe(subject + ' ignored cancellation for more than 13ms; the in-process operation may still be running')
  }
  expect(hookExpired(12, 'beforeStep', cause)).toMatchObject({
    code: 'HOOK_TIMEOUT', message: "turn hook 'beforeStep' exceeded 12ms", cause,
  })
})
