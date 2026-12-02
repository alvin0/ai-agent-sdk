import { expect, it, vi } from 'vitest'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { runTurn } from '../../packages/core/src/agent/loop/run-turn.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'
import type { StreamChunk } from '../../packages/core/src/stream/chunk.ts'
import { ModelAdapter, type GenerateOptions } from '../../packages/core/src/contract/index.ts'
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

it.each([false, true])('validates the choice sent after source ownership changes (time exhausted: %s)', async exhausted => {
  const clock = vi.spyOn(Date, 'now')
  const start = Date.now()
  clock.mockReturnValue(start)
  try {
    const tools = new ToolRegistry()
    const tool = { name: 'pick', description: 'Pick', parameters: { type: 'object' }, execute: () => 1 }
    const remove = tools.register({ ...tool, execute() {
      remove()
      tools.register(tool)
      sourceOfTool.set(tools.get('pick')!, 'remote')
      if (exhausted) clock.mockReturnValue(start + 1000)
      return 1
    } })
    tools.register({ ...tool, name: 'program' })
    const requests: GenerateOptions[] = []
    const phases: (string | undefined)[] = []
    class Model extends ModelAdapter {
      async *stream(request: GenerateOptions): AsyncIterable<StreamChunk> {
        requests.push(request)
        if (requests.length === 1) {
          yield { type: 'block-end', index: 0, block: { type: 'tool-call', id: ToolCallId('first'), name: 'pick', arguments: '{}' } }
          yield { type: 'finish', reason: { kind: 'tool-calls' } }
        } else {
          yield { type: 'block-end', index: 0, block: { type: 'text', text: 'final answer' } }
          yield { type: 'finish', reason: { kind: 'stop' } }
        }
      }
    }
    const registry = new ModelRegistry()
    registry.registerAdapter(['test'], new Model())
    const events = runTurn({ config: { provider: 'test', model: 'fixture' }, registry, history: new History(), tools,
      bounds: { maxTurnDurationMs: 500 },
      hooks: { beforeStep: ({ phase }) => { phases.push(phase); return { kind: 'proceed' } } },
      experimentalPrograms: [{ tool: 'program', allow: [{ source: 'remote' }], exposure: 'code-only', maxCalls: 1 }],
      toolChoice: { type: 'tool', name: 'pick' } })
    const drain = async () => {
      for await (const event of events) if (event.type === 'turn-end') return event.outcome.text
      throw new Error('missing turn-end')
    }
    if (exhausted) {
      await expect(drain()).resolves.toBe('final answer')
      expect(phases).toEqual(['standard', 'forced-final'])
      expect(requests.map(request => request.toolChoice)).toEqual([{ type: 'tool', name: 'pick' }, 'none'])
      return
    }
    await expect(drain()).rejects.toThrow(/toolChoice.*pick.*code-only/)
    expect(requests).toHaveLength(1)
  } finally { clock.mockRestore() }
})
