import { isDetachedMessage } from '../../message/detached.ts'
import type { ContentBlock, Message } from '../../message/index.ts'

/** Read lengths from SDK-owned data in one host effect. */
export function readDetachedTextLengths(message: Message, content: readonly ContentBlock[], kind: string): string | undefined {
  if (!isDetachedMessage(message)) return undefined
  const lengths: number[] = []
  for (let index = 0; index < content.length; index++) {
    if (!Object.hasOwn(content, index)) return undefined
    const block = content[index]
    if (typeof block !== 'object' || block === null || !Object.hasOwn(block, 'type') || block.type !== kind) return undefined
    if (!Object.hasOwn(block, 'text') || !('text' in block) || typeof block.text !== 'string') return undefined
    lengths.push(block.text.length)
  }
  return lengths.join(',')
}
