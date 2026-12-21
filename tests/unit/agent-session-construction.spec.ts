import { createTextMessage } from '../../packages/core/src/message/message.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { expect, it } from 'vitest'
import { defineAgent } from '../../packages/core/src/agent/define/definition.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'

const definition = defineAgent({ id: 'open', instructions: 'Respond.' })

it('opens from one options snapshot and keeps receiver state separate', async () => {
  const registry = new ModelRegistry()
  const limits = { maxModelRequestBytes: 2048 }
  let reads = 0
  const first = definition.createSession({
    registry, conversationId: 'one', compaction: false,
    get runtimeLimits() { reads++; return limits },
  })
  const second = definition.createSession({ registry, conversationId: 'two' })
  try {
    limits.maxModelRequestBytes++
    expect(first.runtimeLimits.maxModelRequestBytes).toBe(2048)
    expect(Object.isFrozen(first.runtimeLimits)).toBe(true)
    expect(first.options.registry).toBe(registry)
    expect(first.options.compaction).toBe(false)
    expect(Object.isFrozen(first.options)).toBe(true)
    expect(reads).toBe(1)
    first.inject('private')
    expect(first.hasUnansweredInput()).toBe(true)
    expect(second.hasUnansweredInput()).toBe(false)
    expect(second.snapshot().conversationId).toBe('two')
  } finally {
    await first.close()
    await second.close()
  }
})

it('validates supplied conversation IDs and propagates snapshot errors unchanged', () => {
  const registry = new ModelRegistry()
  for (const conversationId of [' ', 'a'.repeat(257)]) {
    expect(() => definition.createSession({ registry, conversationId }))
      .toThrow(new TypeError('agent conversationId must be a non-empty string of at most 256 characters'))
  }
  const failure = new Error('option read')
  let thrown: unknown
  try {
    definition.createSession({ registry, get conversationId(): string { throw failure } })
  } catch (error) { thrown = error }
  expect(thrown).toBe(failure)
})

it('keeps empty resources private and recovers the objective from supplied history', async () => {
  const registry = new ModelRegistry()
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('Recover this objective.') })
  const fresh = definition.createSession({ registry })
  const resumed = definition.createSession({ registry, history, tools: [], skills: [], contextSections: [] })
  try {
    expect(fresh.memory.items()).toEqual([])
    expect(fresh.history.entries()).toEqual([])
    expect(fresh.skills).toBeUndefined()
    expect(fresh.contextSections).toBeUndefined()
    expect(resumed.history).toBe(history)
    expect(resumed.memory.items()).toContainEqual(expect.objectContaining({ kind: 'objective' }))
  } finally {
    await fresh.close()
    await resumed.close()
  }
})

it('retains the required broker fault before validating other captured options', () => {
  const agent = defineAgent({ id: 'human', mode: 'deep-human-in-loop', instructions: 'Respond.' })
  expect(() => agent.createSession({ registry: new ModelRegistry(), runtimeLimits: { maxTotalTokens: -1 } }))
    .toThrow(new TypeError("agent 'human' requires a userInput broker in deep-human-in-loop mode"))
})
