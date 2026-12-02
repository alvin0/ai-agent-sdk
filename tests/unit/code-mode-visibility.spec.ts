import { expect, it, vi } from 'vitest'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { runTurn } from '../../packages/core/src/agent/loop/run-turn.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'
import type { StreamChunk } from '../../packages/core/src/stream/chunk.ts'
import { ModelAdapter } from '../../packages/core/src/contract/index.ts'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'
import { sourceOfTool } from '../../packages/core/src/agent/tool/program-grant.ts'
import { modelToolCatalog } from '../../packages/core/src/agent/tool/program-exposure.ts'

it('enumerates a snapshot without resolving grants for each schema', () => {
  const registry = new ToolRegistry()
  for (let i = 0; i < 513; i++) registry.register({ name: 't' + i, description: 'Test',
    parameters: { type: 'object' }, execute: () => true })
  const grants = Array.from({ length: 16 }, (_, i) => ({ tool: 'p' + i, allow: ['t' + i],
    maxCalls: 1, exposure: 'code-only' as const }))
  const get = vi.spyOn(registry, 'get')
  const visible = modelToolCatalog(registry, grants)!
  for (let i = 0; i < 100; i++) expect(visible.schemas()).toHaveLength(497)
  expect(get.mock.calls.length).toBeLessThanOrEqual(grants.length)
})

it('stops before sending a forced choice that became source-owned since the first request', async () => {
  const tools = new ToolRegistry()
  const tool = { name: 'pick', description: 'Pick', parameters: { type: 'object' }, execute: () => 1 }
  const remove = tools.register({ ...tool, execute() {
    remove()
    tools.register(tool)
    sourceOfTool.set(tools.get('pick')!, 'remote')
    return 1
  } })
  let requests = 0
  class Model extends ModelAdapter {
    async *stream(): AsyncIterable<StreamChunk> {
      if (++requests === 1) {
        yield { type: 'block-end', index: 0, block: { type: 'tool-call', id: ToolCallId('first'), name: 'pick', arguments: '{}' } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
      } else yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new Model())
  const events = runTurn({ config: { provider: 'test', model: 'fixture' }, registry, history: new History(), tools,
    experimentalPrograms: [{ tool: 'program', allow: [{ source: 'remote' }], exposure: 'code-only', maxCalls: 1 }],
    toolChoice: { type: 'tool', name: 'pick' } })
  const drain = async () => { for await (const _event of events) { /* consume */ } }
  await expect(drain()).rejects.toThrow(/toolChoice.*pick.*code-only/)
  expect(requests).toBe(1)
})
