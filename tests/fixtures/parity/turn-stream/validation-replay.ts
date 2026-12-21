import { validateStreamChunk } from '../../../../packages/core/src/agent/loop/turn/validation.ts'
import type { StreamChunk } from '../../../../packages/core/src/index.ts'

export const cases = [
  { input: null },
  { input: { type: 'text-delta', index: -1, text: 'bad index' } },
  { input: { type: 'reasoning-delta', index: 0, text: 'bad kind', kind: 'custom' } },
  { input: { type: 'text-delta', index: 0, text: 'bad phase', phase: 'custom' } },
  { input: { type: 'usage', usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 } } },
  { input: { type: 'usage-progress', usage: { reasoningTokens: 1.5 } } },
  { input: { type: 'finish', reason: { kind: 'error', failure: { code: 'ERROR', message: 'failed' } } } },
  { input: { type: 'finish', reason: { kind: 'error', failure: { code: 'ERROR' } } } },
  { input: { type: 'block-end', index: 0, block: { type: 'image', source: { kind: 'data', data: 'bad' } } } },
  { input: { type: 'block-end', index: 0, block: { type: 'tool-result', toolCallId: 'call',
    content: [{ type: 'text', text: 'done' }] } }, limit: 1 },
  { input: { type: 'block-end', index: 0, block: { type: 'tool-result', toolCallId: 'call',
    content: [{ type: 'text', text: 'done' }] } }, limit: 2 },
] as const

export function replayValidation({ input, ...options }: typeof cases[number]) {
  const limit = 'limit' in options ? options.limit as number : 100
  let error: string | null = null
  try { validateStreamChunk(input as unknown as StreamChunk, limit) }
  catch (failure) { error = (failure as Error).message }
  return { input, limit, error }
}
