import { expect, it } from 'vitest'
import { RunEventBuffer } from '../../packages/core/src/agent/accounting/event-buffer.ts'
import { isCapturedCompactionConfig, resolveCompactionConfig } from '../../packages/core/src/agent/memory/compaction-config.ts'
import configs from '../fixtures/parity/memory/compaction-config-glue.json'
import events from '../fixtures/parity/accounting/event-buffer-glue.json'

it.each(configs)('replays compaction config reads for $input', expected => {
  const reads: string[] = []
  const input = expected.input === null ? undefined : new Proxy(expected.input, {
    get(target, key, receiver) {
      reads.push(String(key))
      return Reflect.get(target, key, receiver)
    },
  })
  if (expected.error !== undefined) {
    expect(() => resolveCompactionConfig(input)).toThrow(expect.objectContaining(expected.error))
  } else {
    const config = resolveCompactionConfig(input)
    expect(JSON.parse(JSON.stringify(config))).toEqual(expected.value)
    expect(Object.isFrozen(config)).toBe(expected.frozen)
    expect(isCapturedCompactionConfig(config)).toBe(expected.captured)
    expect(Object.keys(config)).toEqual(expected.keys)
  }
  expect(reads).toEqual(expected.reads)
})

it('replays event buffer admission, release of capacity and FIFO draining', async () => {
  const buffer = new RunEventBuffer<unknown>(2, 12)
  const outcomes: unknown[] = []
  for (const value of events.input.slice(0, 3)) {
    try {
      buffer.push(value)
      outcomes.push('accepted')
    } catch (error) {
      const { name, message, code } = error as Error & { code: string }
      outcomes.push({ name, message, code })
    }
  }
  outcomes.push(await buffer.take())
  buffer.push(events.input[3])
  buffer.close()
  outcomes.push(await buffer.take(), await buffer.take())
  expect(outcomes).toEqual(events.outcomes)
})
