import { getRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'
import type { ContentBlock } from '../../message/index.ts'
import type { ToolCallId } from '../../primitives/index.ts'
import { areUtf16Words, utf16StringFromWords } from '../../primitives/utf16.ts'
import type { HistorySurfaceNode } from '../history/project.ts'
import { estimateBlockTokens, estimateMessageTokens } from './token-estimator.ts'

export function selectMeasuredCompactablePrefix(
  surface: readonly HistorySurfaceNode[],
  retainTokens: number,
  measured?: Float64Array,
): readonly HistorySurfaceNode[] {
  if (surface.length < 2) return []
  const runtime = getRustRuntime()
  if (runtime === undefined) {
    return Object.freeze(surface.slice(0, compatiblePrefixLength(surface, retainTokens, measured)))
  }
  const estimates = measured ?? new Float64Array(surface.length)
  const blocks = compactionToolBlocks(surface, measured === undefined ? estimates : undefined)
  const length = planCompactablePrefix(runtime, estimates, blocks, retainTokens)
  return Object.freeze(surface.slice(0, length))
}

function planCompactablePrefix(
  runtime: RustRuntime, estimates: Float64Array, blocks: number[], retainTokens: number,
): number {
  if (blocks.length >= 48 && blocks.length <= 1_048_576) {
    const planText = Object.getOwnPropertyDescriptor(runtime, 'compactablePrefixLengthText')
      ?.value as RustRuntime['compactablePrefixLengthText']
    if (typeof planText === 'function' && areUtf16Words(blocks)) {
      return planText.call(runtime, estimates, utf16StringFromWords(blocks), retainTokens)
    }
  }
  return runtime.compactablePrefixLength(estimates, Uint32Array.from(blocks), retainTokens)
}

function compactionToolBlocks(surface: readonly HistorySurfaceNode[], estimates?: Float64Array): number[] {
  const ids = new Map<ToolCallId, number>()
  const blocks: number[] = []
  for (let index = 0; index < surface.length; index++) {
    const node = surface[index]!
    let blockTokens = 0
    for (const block of node.message.content) {
      if (estimates !== undefined) blockTokens += estimateBlockTokens(block)
      appendToolBlock(blocks, ids, index, block)
    }
    if (estimates !== undefined) estimates[index] = 4 + blockTokens
  }
  return blocks
}

function appendToolBlock(blocks: number[], ids: Map<ToolCallId, number>, index: number, block: ContentBlock): void {
  if (block.type === 'tool-call') blocks.push(index, callHandle(ids, block.id), 0)
  if (block.type === 'tool-result') blocks.push(index, callHandle(ids, block.toolCallId), 1)
}

function callHandle(ids: Map<ToolCallId, number>, id: ToolCallId): number {
  const existing = ids.get(id)
  if (existing !== undefined) return existing
  const next = ids.size
  ids.set(id, next)
  return next
}

function compatiblePrefixLength(
  surface: readonly HistorySurfaceNode[], retainTokens: number, measured?: Float64Array,
): number {
  let accumulated = 0
  let keepFrom = surface.length
  for (let index = surface.length - 1; index >= 0; index--) {
    accumulated += measured?.[index] ?? estimateMessageTokens(surface[index]?.message)
    keepFrom = index
    if (accumulated >= retainTokens) break
  }
  return balancedPrefixLength(surface, Math.max(1, Math.min(keepFrom, surface.length - 1)))
}

function balancedPrefixLength(surface: readonly HistorySurfaceNode[], split: number): number {
  const calls = indexToolCalls(surface)
  const boundaries = new Int32Array(surface.length + 1)
  for (let index = 0; index < surface.length; index++) {
    for (const block of surface[index]!.message.content) {
      if (block.type !== 'tool-result') continue
      const call = calls.get(block.toolCallId)
      if (call === undefined) return 0
      const from = Math.min(call, index) + 1
      const to = Math.max(call, index) + 1
      boundaries[from] = boundaries[from]! + 1
      boundaries[to] = boundaries[to]! - 1
    }
  }
  let crossing = 0
  let balanced = 0
  for (let index = 0; index <= split; index++) {
    crossing += boundaries[index]!
    if (crossing === 0) balanced = index
  }
  return balanced
}

function indexToolCalls(surface: readonly HistorySurfaceNode[]): ReadonlyMap<ToolCallId, number> {
  const calls = new Map<ToolCallId, number>()
  for (const [index, node] of surface.entries()) {
    for (const block of node.message.content) {
      if (block.type === 'tool-call') calls.set(block.id, index)
    }
  }
  return calls
}
