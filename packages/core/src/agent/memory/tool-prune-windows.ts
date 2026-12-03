import type { TextBlock } from '../../message/index.ts'
import type { RustRuntime } from '../../internal/rust-runtime/index.ts'

export const TOOL_PRUNE_MARKER = '\n…[tool result pruned for context]…\n'

export type StoredToolPruning = {
  readonly before: number
  readonly after: number
  readonly cut: (text: string) => string
}

/** The surface owns frozen strings. Only counts cross the boundary. */
export function planStoredToolPruning(
  runtime: RustRuntime, blocks: readonly TextBlock[], maxChars: number,
): StoredToolPruning | null | undefined {
  let units = 0
  for (const block of blocks) {
    if (typeof block.text !== 'string') return undefined
    units += block.text.length
  }
  if (units <= maxChars) return null
  const lengths = Uint32Array.from(blocks, block => codePointCount(block.text))
  const plan = runtime.planCompactionPrune(maxChars, lengths)
  if (plan.length === 0) return null
  let cursor = 2
  return {
    before: plan[0]!, after: plan[1]!,
    cut(text) {
      const kind = plan[cursor]!
      const head = plan[cursor + 1]!
      const tail = plan[cursor + 2]!
      cursor += 3
      return applyWindow(text, kind, head, tail)
    },
  }
}

function applyWindow(text: string, kind: number, head: number, tail: number): string {
  if (kind === 0) return text
  const prefix = text.slice(0, prefixOffset(text, head))
  if (kind === 1) return prefix
  return prefix + TOOL_PRUNE_MARKER + text.slice(suffixOffset(text, tail))
}

function isLead(unit: number): boolean { return (unit & 0xfc00) === 0xd800 }
function isTrail(unit: number): boolean { return (unit & 0xfc00) === 0xdc00 }
const LEAD_SURROGATE = /[\ud800-\udbff]/

function codePointCount(text: string): number {
  if (!LEAD_SURROGATE.test(text)) return text.length
  let count = 0
  for (let offset = 0; offset < text.length; count++) {
    offset += pointWidth(text, offset)
  }
  return count
}

function pointWidth(text: string, index: number): number {
  return isLead(text.charCodeAt(index)) && isTrail(text.charCodeAt(index + 1)) ? 2 : 1
}

function prefixOffset(text: string, count: number): number {
  let index = 0
  for (let seen = 0; seen < count; seen++) index += pointWidth(text, index)
  return index
}

function suffixOffset(text: string, count: number): number {
  let index = text.length
  for (let seen = 0; seen < count; seen++) {
    index -= isTrail(text.charCodeAt(index - 1)) && isLead(text.charCodeAt(index - 2)) ? 2 : 1
  }
  return index
}
