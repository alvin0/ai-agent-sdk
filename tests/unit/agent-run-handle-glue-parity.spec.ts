import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { defineAgent } from '../../packages/core/src/agent/define/definition.ts'
import { ModelAdapter } from '../../packages/core/src/contract/adapter.ts'
import type { GenerateOptions } from '../../packages/core/src/contract/index.ts'
import type { RuntimeSessionRunHandle } from '../../packages/core/src/internal/rust-host/agent-session-runtime-binding.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'
import type { StreamChunk } from '../../packages/core/src/stream/index.ts'

it('replays the single-consumer run handle, early return and terminal settlement', async () => {
  class Adapter extends ModelAdapter {
    async *stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
      yield { type: 'text-delta', index: 0, text: 'partial' }
      if (!options.signal?.aborted) {
        await new Promise<void>(resolve => options.signal?.addEventListener('abort', () => resolve(), { once: true }))
      }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new Adapter())
  const session = defineAgent({
    id: 'run-handle-fixture', provider: 'fixture', model: 'gpt-6-luna',
    instructions: 'Answer.', compaction: false,
  }).createSession({ registry, conversationId: 'run-handle-fixture-id' })
  const handle = session.stream('hello') as RuntimeSessionRunHandle
  const iterator = handle[Symbol.asyncIterator]()
  const duplicate = handle[Symbol.asyncIterator]()
  const duplicateError = await duplicate.next().catch(error => ({ name: error.name, message: error.message }))
  let consumed = false
  while (!consumed) {
    const item = await iterator.next()
    if (item.done) break
    consumed = item.value.type === 'text-delta'
  }
  const stopped = await iterator.return?.('stop')
  const exhausted = await iterator.next()
  const report = await handle.report
  const failure = await handle.result.catch(error => ({
    name: error.name, code: error.code, sameReport: error.report === report, sameRun: error.runId === handle.runId,
  }))
  await handle.eventsSettled
  await session.whenIdle()
  const result = {
    duplicateError, consumed, stopped, exhausted, status: report.status, failure,
    frozen: Object.isFrozen(handle), running: session.isRunning, toolSources: await handle.toolSourceSnapshots,
  }
  await session.close()
  const fixture = new URL('../fixtures/parity/agent-definition/run-handle-glue.json', import.meta.url)
  expect(result).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
