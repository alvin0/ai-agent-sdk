import { expect, it, vi } from 'vitest'
import { AgentMemory, type AgentMemorySeed } from '../../packages/core/src/agent/memory/memory.ts'
import { createTextMessage } from '../../packages/core/src/message/index.ts'
import recording from '../fixtures/parity/memory/storage.json'

it('replays the recorded memory storage, restoration and objective transactions', () => {
  const clock = vi.spyOn(Date.prototype, 'toISOString').mockReturnValue(recording.now)
  let memory = new AgentMemory([], recording.limits)
  try {
    const results = recording.operations.map(([kind, data, other]) => {
      try {
        switch (kind) {
          case 'remember': return memory.remember(data as AgentMemorySeed)
          case 'forget': return memory.forget(data as string)
          case 'capture': return memory.captureOriginalObjective(createTextMessage(data as string)) ?? null
          case 'rewrite':
            memory.rewriteCapturedObjective((data as string[]).map(text => createTextMessage(text)),
              createTextMessage(other as string))
            return null
          case 'resume': memory = AgentMemory.fromSnapshot(memory.snapshot(), recording.limits); return null
          case 'snapshot': return memory.snapshot()
          default: throw new Error(`Unexpected memory operation '${String(kind)}'`)
        }
      } catch (error) {
        const { name, message } = error as Error
        return { name, message }
      }
    })
    expect(results).toEqual(recording.results)
  } finally {
    clock.mockRestore()
  }
})
