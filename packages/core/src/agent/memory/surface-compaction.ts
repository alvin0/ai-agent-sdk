/** Surface range selection and lossless-log tool-result pruning. */

import { getRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'
import { createMessage, type ContentBlock, type Message, type TextBlock } from '../../message/index.ts'
import type { History } from '../history/history.ts'
import { isStoredHistorySurface, type HistorySurfaceNode } from '../history/project.ts'
import { retainLatestImagesInMessages } from '../history/image-retention.ts'
import { selectMeasuredCompactablePrefix } from './compaction-prefix.ts'
import { planStoredToolPruning, TOOL_PRUNE_MARKER, type StoredToolPruning } from './tool-prune-windows.ts'

/** Measure and summarize the same retained images the next model request will receive. */
export function compactionModelView(
  history: History, surface: readonly HistorySurfaceNode[], pinned: readonly Message[],
): { pinned: readonly Message[]; surface: readonly HistorySurfaceNode[] } {
  const policy = history.imageRetentionPolicy()
  if (policy === undefined) return { pinned, surface }
  const { messages } = retainLatestImagesInMessages([...pinned, ...surface.map(node => node.message)], policy)
  return {
    pinned: messages.slice(0, pinned.length),
    surface: Object.freeze(surface.map((node, index) => Object.freeze({
      seq: node.seq, message: messages[pinned.length + index]!,
    }))),
  }
}

export function selectCompactablePrefix(
  surface: readonly HistorySurfaceNode[],
  retainTokens: number,
): readonly HistorySurfaceNode[] {
  return selectMeasuredCompactablePrefix(surface, retainTokens)
}

/** Replace oversized model-visible tool text while retaining the full original log entry. */
export function pruneToolResults(
  history: History,
  surface: readonly HistorySurfaceNode[],
  maxChars: number,
): number {
  const runtime = toolPruningRuntime(surface, maxChars)
  let pruned = 0
  for (const node of surface) {
    if (node.message.source.kind !== 'tool') continue
    const textBlocks = toolTextBlocks(node.message.content)
    const pruning = planToolPruning(runtime, textBlocks, maxChars)
    if (pruning === undefined) continue
    const sourceEntry = history.entries().find(entry => entry.seq === node.seq)
    if (sourceEntry?.event.kind !== 'tool-result') continue
    const cut = pruning.windows?.cut ?? compatibleCut(maxChars, textBlocks.length)
    const content = rewriteToolText(node.message, cut)
    const replacement = createMessage({ role: 'user', source: node.message.source, content })
    const charsAfter = pruning.windows?.after ?? countToolText(toolTextBlocks(content))
    history.appendBatch([
      { event: {
        kind: 'compaction-prune', callId: sourceEntry.event.callId,
        originalSeq: node.seq, charsBefore: pruning.before, charsAfter,
      } },
      {
        event: { ...sourceEntry.event, message: replacement },
        surfaceOp: { op: 'replace', from: node.seq, to: node.seq, targets: [node.seq] },
      },
    ])
    pruned++
  }
  return pruned
}

function toolPruningRuntime(surface: readonly HistorySurfaceNode[], maxChars: number): RustRuntime | undefined {
  if (isStoredHistorySurface(surface) && Number.isSafeInteger(maxChars) && maxChars >= 0) return getRustRuntime()
  return undefined
}

function planToolPruning(
  runtime: RustRuntime | undefined, textBlocks: readonly TextBlock[], maxChars: number,
): { before: number; windows?: StoredToolPruning } | undefined {
  const windows = runtime === undefined ? undefined : planStoredToolPruning(runtime, textBlocks, maxChars)
  if (windows === null) return undefined
  if (windows !== undefined) return { before: windows.before, windows }
  const before = countToolText(textBlocks)
  return before <= maxChars ? undefined : { before }
}

function toolTextBlocks(content: readonly ContentBlock[]): TextBlock[] {
  return content.flatMap(block => block.type === 'tool-result'
    ? block.content.filter((child): child is TextBlock => child.type === 'text')
    : [])
}

function countToolText(blocks: readonly TextBlock[]): number {
  return blocks.reduce((total, block) => total + [...block.text].length, 0)
}

function compatibleCut(maxChars: number, count: number): (text: string) => string {
  const perBlock = Math.max(1, Math.floor(maxChars / Math.max(1, count)))
  return text => truncateMiddleCodePoints(text, perBlock)
}

function rewriteToolText(message: Message, cut: (text: string) => string): ContentBlock[] {
  return message.content.map(block => block.type !== 'tool-result'
    ? block
    : {
      ...block,
      content: block.content.map(child => child.type === 'text' ? { ...child, text: cut(child.text) } : child),
    })
}

function truncateMiddleCodePoints(value: string, maxChars: number): string {
  const points = [...value]
  if (points.length <= maxChars) return value
  const marker = [...TOOL_PRUNE_MARKER]
  if (maxChars <= marker.length) return points.slice(0, maxChars).join('')
  const head = Math.ceil((maxChars - marker.length) / 2)
  const tail = Math.floor((maxChars - marker.length) / 2)
  return [...points.slice(0, head), ...marker, ...points.slice(points.length - tail)].join('')
}
