import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { isDetachedMessage } from '../../message/detached.ts'
import type { Message, TextBlock, ToolCallBlock } from '../../message/index.ts'
import type { CharacterBudget } from './compaction-content.ts'

const marker = '\n…[truncated for compaction]…\n'
const argumentPlaceholder = '{"_compacted":true}'
const localBudgets = new WeakSet<CharacterBudget>()

export interface ReplayRewrite {
  text(value: string): TextBlock
  toolCall(block: ToolCallBlock): ToolCallBlock
}

export function createReplayCharacterBudget(remaining: number): CharacterBudget {
  const budget = { remaining }
  localBudgets.add(budget)
  return budget
}

export function createReplayWindows(
  message: Message, maxChars: number, budget: CharacterBudget,
): (ReplayRewrite & { finish(): void }) | undefined {
  if (!isDetachedMessage(message) || !localBudgets.has(budget)
    || !Number.isSafeInteger(maxChars) || maxChars < 0
    || !Number.isSafeInteger(budget.remaining) || budget.remaining < 0) return undefined
  const runtime = getRustRuntime()
  if (runtime === undefined) return undefined
  const leaves: (TextBlock | ToolCallBlock)[] = []
  const facts: number[] = []
  let compatible = true

  const finish = (): void => {
    if (leaves.length === 0) return
    const plan = runtime.planCompactionReplay(maxChars, budget.remaining, Float64Array.from(facts))
    for (const [index, leaf] of leaves.entries()) applyWindow(leaf, plan, 1 + 3 * index)
    budget.remaining = plan[0]!
    leaves.length = 0
    facts.length = 0
  }
  const collect = (leaf: TextBlock | ToolCallBlock, value: string): void => {
    if (compatible && typeof value === 'string') {
      leaves.push(leaf)
      facts.push(leaf.type === 'text' ? 0 : 1, value.length)
      return
    }
    finish()
    compatible = false
    if (leaf.type === 'text') leaf.text = boundedText(value, maxChars, budget)
    else leaf.arguments = boundedToolArguments(value, maxChars, budget)
  }
  return {
    text: value => {
      const leaf: TextBlock = { type: 'text', text: value }
      collect(leaf, value)
      return leaf
    },
    toolCall: leaf => {
      collect(leaf, leaf.arguments)
      return leaf
    },
    finish,
  }
}

function applyWindow(leaf: TextBlock | ToolCallBlock, plan: Float64Array, offset: number): void {
  const kind = plan[offset]
  if (leaf.type === 'text') {
    if (kind === 1) leaf.text = leaf.text.slice(0, plan[offset + 1]!)
    if (kind === 2) leaf.text = middleWindow(leaf.text, plan[offset + 1]!, plan[offset + 2]!)
  } else {
    if (kind === 3) leaf.arguments = argumentPlaceholder
    if (kind === 4) leaf.arguments = '{}'
  }
}

export function boundedText(value: string, maxChars: number, budget: CharacterBudget): string {
  const allowed = Math.max(0, Math.min(maxChars, budget.remaining))
  const result = truncateMiddle(value, allowed)
  budget.remaining -= result.length
  return result
}

export function boundedToolArguments(value: string, maxChars: number, budget: CharacterBudget): string {
  const allowed = Math.max(0, Math.min(maxChars, budget.remaining))
  if (value.length <= allowed) {
    budget.remaining -= value.length
    return value
  }
  if (argumentPlaceholder.length <= allowed) {
    budget.remaining -= argumentPlaceholder.length
    return argumentPlaceholder
  }
  return '{}'
}

function truncateMiddle(value: string, maxChars: number): string {
  if (value.length <= maxChars) return value
  if (maxChars <= marker.length) return value.slice(0, maxChars)
  const head = Math.ceil((maxChars - marker.length) / 2)
  const tail = Math.floor((maxChars - marker.length) / 2)
  return middleWindow(value, head, tail)
}

function middleWindow(value: string, head: number, tail: number): string {
  return value.slice(0, head) + marker + value.slice(value.length - tail)
}
