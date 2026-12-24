import { isDetachedMessage } from '../../message/detached.ts'
import type { ContentBlock, Message } from '../../message/index.ts'

/** The length of an own text block of one kind. */
function textLength(block: unknown, kind: string): number | undefined {
  if (typeof block !== 'object' || block === null || !Object.hasOwn(block, 'type')) return undefined
  if (!('type' in block) || block.type !== kind || !Object.hasOwn(block, 'text') || !('text' in block)) return undefined
  return typeof block.text === 'string' ? block.text.length : undefined
}

/** Read lengths from SDK-owned data in one host effect. */
export function readDetachedTextLengths(message: Message, content: readonly ContentBlock[],
  kind: string): string | undefined {
  if (!isDetachedMessage(message)) return undefined
  const lengths: number[] = []
  for (let index = 0; index < content.length; index++) {
    const length = Object.hasOwn(content, index) ? textLength(content[index], kind) : undefined
    if (length === undefined) return undefined
    lengths.push(length)
  }
  return lengths.join(',')
}
