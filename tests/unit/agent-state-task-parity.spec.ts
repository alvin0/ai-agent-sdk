import { expect, it } from 'vitest'
import { compactionSummaryHooks } from '../../packages/core/src/agent/memory/compaction-summary.ts'
import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import { resolveCompactionConfig } from '../../packages/core/src/agent/memory/compaction-config.ts'
import { createSkillTools, defineSkill, defineSkillProvider, SkillCatalog } from '../../packages/core/src/agent/skill/index.ts'
import { createTextMessage } from '../../packages/core/src/message/index.ts'
import { applyModelCallUsagePolicy, type UsagePolicyResult } from '../../packages/core/src/agent/accounting/ledger-policy.ts'
import { History, type HistorySnapshot } from '../../packages/core/src/agent/history/index.ts'
import { createContextOptimizer } from '../../packages/core/src/agent/memory/context-optimizer.ts'
import { createMemorySpillStore } from '../../packages/core/src/agent/tool/output-budget.ts'
import type { ModelCallReport, SafeErrorRecord } from '../../packages/core/src/observation/index.ts'
import discovery from '../fixtures/parity/skill/discovery.json'
import estimatorRows from '../fixtures/parity/accounting/estimator.json'
import optimizerRow from '../fixtures/parity/memory/optimizer.json'
import resourceFile from '../fixtures/parity/skill/resources.json'
import summarizerRows from '../fixtures/parity/memory/summarizer.json'

it.each(resourceFile.cases)('replays the TypeScript skill resource task %#', async row => {
  const { operation, options, ...input } = row.input
  const catalog = new SkillCatalog([defineSkill({
    id: 'fixture', description: 'Resource fixture', instructions: 'Follow the guide.',
    resources: resourceFile.resources,
  })])
  await catalog.discover()
  await catalog.activate(input.skillId)
  const tools = createSkillTools(catalog, options, () => ({}))
  const tool = tools.find(tool => tool.name === (
    operation === 'search' ? 'search_skill_resources' : 'read_skill_resource'))!
  const result = tool.execute(tool.parse!(input), {
    signal: new AbortController().signal,
  } as Parameters<typeof tool.execute>[1])
  if (row.error) await expect(result).rejects.toMatchObject(row.error)
  else await expect(result).resolves.toBe(row.output)
})

it.each(summarizerRows)('replays the TypeScript compaction stream %#', async row => {
  let captured: unknown
  const input = {
    config: () => ({ provider: 'fixture', model: 'summary' }),
    policy: { ...resolveCompactionConfig({ maxSummaryTokens: 100 }), maxSummaryStreamEvents: 5 },
    registry: {
      async resolveModelInfo() { return { maxOutputTokens: 80, context: { contextWindow: 71 } } },
      async prepareCall(config: object) {
        captured = config
        return { config, stream() { return {
          async *[Symbol.asyncIterator]() { yield* row.chunks },
          report: Promise.resolve({}),
        } } }
      },
    },
  }
  // The compactor drives this Rust summary task directly with the facade's host hooks.
  const result = requireRustRuntime().coreJsGlue('compactionSummary', [input, {}, [createTextMessage('Original request')], '', [], {
    signal: new AbortController().signal, customInstructions: undefined,
  }, compactionSummaryHooks]) as Promise<unknown>
  if (row.error) await expect(result).rejects.toMatchObject(row.error)
  else await expect(result).resolves.toEqual(row.output)
  expect(captured).toEqual(row.prepared)
})

it('replays TypeScript skill discovery and activation across revisions', async () => {
  let revision = 0
  const sources: string[] = []
  const provider = defineSkillProvider({
    kind: 'skill-provider', id: 'discovery',
    async list() { sources.push(this.id); return discovery.revisions[revision++]! },
    async load(item) {
      return { id: item.id, name: item.name, description: item.description, instructions: 'Instructions' }
    },
  })
  const catalog = new SkillCatalog([provider, defineSkill({
    id: 'direct', description: 'Direct instructions', instructions: 'Instructions',
  })], { allowedSkillIds: ['direct', 'remote'] })
  for (const [index, step] of discovery.steps.entries()) {
    const request = catalog.discover()
    if (step.error) await expect(request).rejects.toMatchObject(step.error)
    else await request
    if (index === 0) await catalog.activate('remote')
    expect(catalog.summaries().map(item => [item.id, item.description])).toEqual(step.retained)
    expect(catalog.isActivated('remote')).toBe(step.activated)
  }
  expect(sources).toEqual(discovery.sources)
})

it.each(estimatorRows)('replays TypeScript usage estimates %#', async row => {
  const errors: SafeErrorRecord[] = []
  let output: UsagePolicyResult | undefined
  await applyModelCallUsagePolicy({
    report: row.report as ModelCallReport,
    request: { provider: 'fixture', model: 'fixture', messages: [] },
    action: 1,
    usagePolicy: { onMissing: 'estimate', estimator: { id: 'fixture', async estimate() { return row.estimate } },
      estimateTimeoutMs: 250 },
    runId: 'run',
    signal: new AbortController().signal,
    closed: () => false,
    errors,
    policyErrorIndex: 0,
    finish(result) {
      output = result
      return { report: result.accepted, usageRequired: result.usageRequired, usageUnavailable: false }
    },
  })
  expect(output).toEqual(row.result)
  expect(errors).toEqual(row.errors)
})

it('replays TypeScript observation capture, exposure and packing', async () => {
  const history = History.fromSnapshot(optimizerRow.snapshot as unknown as HistorySnapshot)
  const optimizer = createContextOptimizer({ ...optimizerRow.options, store: createMemorySpillStore() })
  const signal = new AbortController().signal
  for (const [step, expected] of optimizerRow.rounds.entries()) {
    const snapshot = history.snapshot()
    const decision = await optimizer.hooks.beforeStep!({
      turn: 0, step, snapshot, messages: history.messages(), signal, emit: async () => {},
    })
    if (decision.kind !== 'proceed') throw new Error(decision.reason)
    const messages = decision.messages!
    await optimizer.hooks.checkpoint!({
      kind: 'before-model-request', request: { provider: 'fixture', model: 'm', messages }, snapshot,
    })
    const result = messages.at(-1)?.content[0]
    expect(result?.type === 'tool-result' && result.content[0]?.type === 'text'
      ? result.content[0].text : undefined).toBe(expected)
  }
  expect(optimizer.metrics()).toEqual(optimizerRow.metrics)
})
