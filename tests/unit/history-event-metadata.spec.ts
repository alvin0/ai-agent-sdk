import { describe, expect, it } from 'vitest'
import { createMessage, createTextMessage, createToolResultMessage, ToolCallId } from '@alvin0/ai-agent-sdk-core'
import { History, type HistoryEvent } from '@alvin0/ai-agent-sdk-core/agent'

const callId = ToolCallId('\ud800tool')
const at = '2026-01-01T00:00:00.000Z'
const start = { kind: 'compaction-start', compactionId: '\ud800job', at, trigger: 'manual' } as const
const toolCall = { kind: 'tool-call', callId, name: 'read', rawArguments: '{}' } as const
const prune = { kind: 'compaction-prune', callId, originalSeq: 1, charsBefore: 15, charsAfter: 10 } as const
const malformed = (value: unknown): HistoryEvent => value as HistoryEvent

function assistant() {
  return {
    kind: 'assistant' as const,
    message: createMessage({
      role: 'assistant', source: { kind: 'model', provider: 'mock', model: 'fixture' },
      content: [{ type: 'text', text: 'assistant' }],
    }),
  }
}

describe('history event metadata', () => {
  it('checks assistant metadata in legacy order and accepts exact safe integer values', () => {
    const history = new History()
    const event = assistant()
    expect(() => history.append(malformed({ ...event, interrupted: false, usage: [], omittedImages: 0 })))
      .toThrow(/^history entry 1 assistant\.interrupted must be true when present$/)
    expect(() => history.append(malformed({ ...event, usage: [], omittedImages: 0 })))
      .toThrow(/^history entry 1 assistant\.usage must be an object$/)
    expect(() => history.append(malformed({
      ...event, usage: { outputTokens: '0', cacheReadTokens: -Infinity }, omittedImages: 0,
    }))).toThrow(/^history entry 1 assistant\.usage\.inputTokens must be a non-negative integer$/)
    expect(() => history.append(malformed({
      ...event, usage: { inputTokens: 0, outputTokens: 0, cacheReadTokens: -Infinity },
    }))).toThrow(/^history entry 1 assistant\.usage\.cacheReadTokens must be a non-negative integer$/)
    expect(() => history.append(malformed({ ...event, omittedImages: Number.MAX_SAFE_INTEGER + 1 })))
      .toThrow(/^history entry 1 assistant\.omittedImages must be a positive integer when present$/)
    expect(history.append({
      ...event, interrupted: true,
      usage: { inputTokens: -0, outputTokens: Number.MAX_SAFE_INTEGER }, omittedImages: Number.MAX_SAFE_INTEGER,
    }).seq).toBe(1)
  })

  it('uses the clone after caller getters and retains original ordered tool errors', () => {
    const history = new History()
    const observations: string[] = []
    const changing = {
      kind: 'tool-call' as const, callId,
      get name() { observations.push('name'); return 'read' },
      get rawArguments() {
        observations.push('arguments')
        return observations.length === 4 ? 'detached' : 'preflight'
      },
    }
    expect(history.append(changing).event).toEqual({ ...toolCall, rawArguments: 'detached' })
    expect(observations).toEqual(['name', 'arguments', 'name', 'arguments'])
    expect(() => history.append(malformed({ ...toolCall, name: '\ufeff', rawArguments: 42 })))
      .toThrow("duplicate tool-call event id '" + callId + "'")
    expect(() => history.append(malformed({ ...toolCall, callId: 'another', name: '\ufeff', rawArguments: 42 })))
      .toThrow(/^history entry 2 tool-call\.name must be a non-empty string$/)
    const mismatched = createToolResultMessage({
      callId: ToolCallId('\ufffdtool'), content: [{ type: 'text', text: 'result' }], isError: false,
    })
    expect(() => history.append(malformed({ kind: 'tool-result', callId, message: mismatched, result: null })))
      .toThrow(/^history entry 2 tool-result\.message\.source\.callId must match its tool-result event$/)
    const wrongBlock = createMessage({
      role: 'user', source: { kind: 'tool', callId },
      content: [{ type: 'tool-result', toolCallId: ToolCallId('wrong'), content: [] }],
    })
    expect(() => history.append(malformed({ kind: 'tool-result', callId, message: wrongBlock, result: null })))
      .toThrow(/^history entry 2 tool-result\.message must carry exactly one matching tool-result block$/)
    const message = createToolResultMessage({ callId, content: [], isError: false })
    expect(history.append({
      kind: 'tool-result', callId, message, result: { isError: false, content: [], value: null },
    }).seq).toBe(2)
  })

  it('rolls back earlier writes, correlation ids, compaction state, and replacement generation on rejection', () => {
    const history = new History()
    const original = history.append({ kind: 'user', message: createTextMessage('original') })
    const writes = [
      { event: { kind: 'user' as const, message: createTextMessage('replacement') },
        surfaceOp: { op: 'replace' as const, from: original.seq, to: original.seq } },
      { event: toolCall }, { event: start },
    ]
    expect(() => history.appendBatch([...writes, { event: { ...prune, charsAfter: 16 } }]))
      .toThrow(/^history entry 5 compaction-prune\.charsAfter cannot exceed charsBefore$/)
    expect(history.entries()).toEqual([original])
    expect(history.entries()[0]).toBe(original)
    expect(history.surface().map(node => node.seq)).toEqual([1])
    expect(history.generation()).toBe(0)
    expect(history.appendBatch([...writes, { event: prune }]).map(entry => entry.seq)).toEqual([2, 3, 4, 5])
    expect(history.generation()).toBe(1)
  })

  it('enforces timestamp, summary token and end-metric precedence when restoring and appending', () => {
    const history = new History()
    const original = history.append({ kind: 'user', message: createTextMessage('original') })
    expect(() => history.append({ ...start, at: '2026-01-01' }))
      .toThrow(/^history entry 2 compaction-start\.at must be an ISO timestamp$/)
    history.append(start)
    const summary = {
      kind: 'compaction-summary' as const, compactionId: start.compactionId, summary: 'summary',
      shadowedSeqs: [original.seq], estimatedTokensBefore: 100, estimatedTokensAfter: 20,
      provider: 'mock', model: 'fixture',
    }
    expect(() => History.fromSnapshot({ version: 1, entries: [
      ...history.entries(), {
        seq: 3, surfaceOp: 'append',
        event: { ...summary, estimatedTokensAfter: 101, provider: '' },
      },
    ] })).toThrow(/^history entry 3 compaction-summary\.estimatedTokensAfter cannot exceed estimatedTokensBefore$/)
    history.append(summary)
    const end = { kind: 'compaction-end', compactionId: start.compactionId, at, status: 'completed' } as const
    expect(() => history.append({ ...end, backoffReason: 'low-savings' }))
      .toThrow(/^history entry 4 compaction-end\.backoffReason and cooldownSteps must be set together$/)
    expect(() => history.append({ ...end, cooldownSteps: 1, backoffReason: 'low-savings' }))
      .toThrow(/^history entry 4 compaction-end\.backoffReason requires thresholdTokens$/)
    history.append({ ...end, cooldownSteps: 1, backoffReason: 'low-savings', thresholdTokens: 100 })
    expect(History.fromSnapshot(history.snapshot()).snapshot()).toEqual(history.snapshot())
  })
})
