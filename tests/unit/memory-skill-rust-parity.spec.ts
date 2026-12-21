import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import {
  AgentMemory, estimateContextTokens, resolveMemoryConfig,
} from '../../packages/core/src/agent/memory/index.ts'
import { resolveCompactionBudget } from '../../packages/core/src/agent/memory/compaction-budget.ts'
import { defineSkill, defineSkillProvider, renderSkillCatalog, SkillCatalog } from '../../packages/core/src/agent/skill/index.ts'
import { renderSkill, resourceChunk } from '../../packages/core/src/agent/skill/tool-helpers.ts'
import { memoryStoreKey } from '../../packages/core/src/composition/memory/key.ts'

interface Recording {
  operation: string
  input: Record<string, unknown>
  output?: unknown
  error?: { name: string; message: string }
}

function recording(area: string): Recording[] {
  return JSON.parse(readFileSync(new URL(`../fixtures/parity/${area}/policy.json`, import.meta.url), 'utf8')) as Recording[]
}

function replay({ operation, input }: Recording): unknown {
  switch (operation) {
    case 'define': return defineSkill(input as unknown as Parameters<typeof defineSkill>[0])
    case 'render': return 'snapshot' in input
      ? AgentMemory.fromSnapshot(input.snapshot as Parameters<typeof AgentMemory.fromSnapshot>[0])
        .render(input.maxChars as number)
      : renderSkill(input.skill as Parameters<typeof renderSkill>[0], input.maxChars as number)
    case 'chunk': return resourceChunk(input.content as string, input.offset as number, input.maxChars as number)
    case 'catalog': return renderSkillCatalog(input.instructions as string,
      input.summaries as Parameters<typeof renderSkillCatalog>[1], input.options as Parameters<typeof renderSkillCatalog>[2])
    case 'objective': return new AgentMemory([], { maxItemChars: input.maxChars as number })
      .captureOriginalObjective(input.message as Parameters<AgentMemory['captureOriginalObjective']>[0])?.content
    case 'config': return resolveMemoryConfig(input as Parameters<typeof resolveMemoryConfig>[0])
    case 'key': return memoryStoreKey(input as unknown as Parameters<typeof memoryStoreKey>[0],
      input.agentId as string, input.conversationId as string)
    case 'budget': return resolveCompactionBudget(input.policy as Parameters<typeof resolveCompactionBudget>[0],
      input.budget as Parameters<typeof resolveCompactionBudget>[1], input.total as number)
    case 'estimate': return estimateContextTokens(input as unknown as Parameters<typeof estimateContextTokens>[0])
    default: throw new Error(`Unexpected recording operation '${operation}'`)
  }
}

for (const area of ['memory', 'skill']) {
  it.each(recording(area))(`replays recorded ${area} $operation behavior`, row => {
    if (row.error) expect(() => replay(row)).toThrow(expect.objectContaining(row.error))
    else expect(replay(row)).toEqual(row.output)
  })
}

it('preserves a value thrown by a skill manifest iterator', () => {
  const failure = Symbol('manifest failure')
  const resourceManifest = {
    *[Symbol.iterator]() { throw failure },
  } as unknown as NonNullable<Parameters<typeof defineSkill>[0]['resourceManifest']>
  let thrown: unknown
  try {
    defineSkill({ id: 'parity', description: 'Fixture', instructions: 'Fixture', resourceManifest })
  } catch (error) {
    thrown = error
  }
  expect(thrown).toBe(failure)
})

it('preserves a skill provider callback receiver and rejection value', async () => {
  const failure = { cause: 'discovery failed' }
  const provider = defineSkillProvider({
    kind: 'skill-provider', id: 'parity',
    async list() { expect(this).toBe(provider); throw failure },
    async load() { return undefined },
  })
  await expect(new SkillCatalog([provider]).discover()).rejects.toBe(failure)
})

it('captures an admitted resource before advancing the manifest iterator', () => {
  const failure = Symbol('resource capture')
  const order: string[] = []
  const resource = {
    path: 'first.txt',
    get extra(): never { order.push('capture'); throw failure },
  }
  const resourceManifest = {
    *[Symbol.iterator]() {
      try {
        yield resource
        order.push('advance')
      } finally {
        order.push('close')
      }
    },
  } as unknown as NonNullable<Parameters<typeof defineSkill>[0]['resourceManifest']>
  let thrown: unknown
  try {
    defineSkill({ id: 'parity', description: 'Fixture', instructions: 'Fixture', resourceManifest })
  } catch (error) {
    thrown = error
  }
  expect(thrown).toBe(failure)
  expect(order).toEqual(['capture', 'close'])
})
