import { History, type HistorySnapshot } from '../../packages/core/src/agent/history/history.ts'
import { normalizeToolPairing } from '../../packages/core/src/agent/history/normalize.ts'
import { projectHistorySurface } from '../../packages/core/src/agent/history/project.ts'
import { sanitizeForSummary } from '../../packages/core/src/agent/memory/compaction-content.ts'
import { resolveMemoryConfig, type AgentMemoryConfig, type AgentMemoryConfigInput } from '../../packages/core/src/agent/memory/memory.ts'
import { createReplayCharacterBudget } from '../../packages/core/src/agent/memory/summary-replay-windows.ts'
import { SkillCatalog } from '../../packages/core/src/agent/skill/catalog.ts'
import { defineSkillProvider, type SkillCandidate, type SkillSummary } from '../../packages/core/src/agent/skill/definition.ts'
import { createSkillTools, renderSkillCatalog, resolveSkillOptions, type ResolvedAgentSkillOptions } from '../../packages/core/src/agent/skill/tools.ts'
import { createMessage, freezeMessage, type ContentBlock, type Message } from '../../packages/core/src/message/index.ts'
import { MessageId, ToolCallId } from '../../packages/core/src/primitives/index.ts'

type RecordedError = { name: string; message: string }

function errorOf(run: () => unknown): RecordedError | undefined {
  try { run() } catch (error) {
    const { name, message } = error as Error
    return { name, message }
  }
  return undefined
}

export function recordHistory(): {
  input: readonly Message[]; snapshot: HistorySnapshot; projected: number[]; normalized: string[]; error: RecordedError | undefined
} {
  const history = new History()
  const first = freezeMessage({ id: MessageId('first'), role: 'user', source: { kind: 'user' },
    content: [{ type: 'text', text: 'original' }] })
  const second = freezeMessage({ id: MessageId('second'), role: 'assistant', source: { kind: 'model', provider: 'test', model: 'test' },
    content: [{ type: 'tool-call', id: ToolCallId('open'), name: 'fixture', arguments: '{}' }] })
  const revised = { ...first, id: MessageId('revised') }
  history.append({ kind: 'user', message: first })
  history.append({ kind: 'assistant', message: second })
  history.append({ kind: 'user', message: revised }, { op: 'replace', from: 1, to: 1, targets: [1] })
  const snapshot = history.snapshot()
  const invalid = { ...snapshot, entries: [...snapshot.entries, { seq: 4, event: { kind: 'user', message: first },
    surfaceOp: 'append' }] } as Parameters<typeof History.fromSnapshot>[0]
  const restored = History.fromSnapshot(snapshot)
  const args = { input: restored.messages(), snapshot }
  return { ...args, projected: projectHistorySurface(snapshot.entries).map(node => node.seq),
    normalized: normalizeToolPairing(args.input).map(({ id }) => id), error: errorOf(() => History.fromSnapshot(invalid)) }
}

export function recordMemory(): {
  options: AgentMemoryConfigInput; config: AgentMemoryConfig; raw: readonly ContentBlock[]; limit: number
  remaining: number; replay: readonly ContentBlock[]; budget: number
} {
  const options = { maxItems: 2, maxItemChars: 16, maxStoredChars: 32,
    seed: [{ id: 'a', kind: 'fact' as const, content: ' remembered ' }] }
  const limit = 7
  const remaining = 10
  const message = createMessage({ role: 'assistant', source: { kind: 'app', producer: 'fixture' }, content: [
    { type: 'tool-call', id: ToolCallId('work'), name: 'fixture', arguments: '{"oversize":true}' },
    { type: 'text', text: '😀abcdefghij' },
    { type: 'text', text: 'tail' },
  ] })
  const budget = createReplayCharacterBudget(remaining)
  const replay = sanitizeForSummary(message, limit, budget)
  return { options, config: resolveMemoryConfig(options), raw: message.content, limit, remaining,
    replay: replay.content, budget: budget.remaining }
}

export async function recordSkill(): Promise<{
  candidate: SkillCandidate; calls: string[]; summaries: readonly SkillSummary[]; options: ResolvedAgentSkillOptions
  prompt: string; tools: string[]; instructions: string | undefined
}> {
  const calls: string[] = []
  const candidate = { id: 'local', name: 'Local', description: 'Local instructions', source: 'fixture',
    provider: 'fixture-provider', invocation: { modelInvocable: true, userInvocable: true } }
  const provider = defineSkillProvider({
    kind: 'skill-provider', id: candidate.provider,
    async list() { calls.push('list'); return [candidate, candidate] },
    async load({ id }) { calls.push(`load:${id}`); return { id, description: 'Local instructions', instructions: 'do work' } },
  })
  const catalog = new SkillCatalog([provider], { onDiagnostic: item => calls.push(item.reason) })
  const summaries = await catalog.discover()
  const options = resolveSkillOptions({ maxCatalogChars: 512 })
  const tools = createSkillTools(catalog, options, () => ({}))
  const skill = await catalog.activate('local')
  return { candidate, calls, summaries, options, prompt: renderSkillCatalog('Base', summaries, options),
    tools: tools.map(tool => tool.name), instructions: skill?.instructions }
}
