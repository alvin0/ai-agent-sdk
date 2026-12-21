import { BlockAssembler } from '../../../../packages/core/src/stream/assembler.ts'
import type { AssistantTextPhase } from '../../../../packages/core/src/message/content.ts'
import type { StreamChunk } from '../../../../packages/core/src/stream/chunk.ts'

export function recordAssemblerGlue() {
  const assembler = new BlockAssembler()
  const chunk: StreamChunk = { type: 'text-delta', index: 9, text: '\ud800', phase: 'answer' as AssistantTextPhase }
  const second: StreamChunk = { type: 'text-delta', index: 9, text: 'é' }
  for (const next of [chunk, second]) assembler.push(next)
  const blocks = assembler.blocks()
  const final = { type: 'text', text: 'final' } as const
  assembler.push({ type: 'block-end', index: 9, block: final })
  let reads = 0
  assembler.push({ type: 'text-delta', index: 9, get text() { reads++; return 'ignored' } })
  const projected = assembler.textBlocks()
  return {
    chunks: [chunk, second], blocks, projected, reads,
    retained: assembler.blocks()[0] === final && projected[0]?.block === final,
  }
}
