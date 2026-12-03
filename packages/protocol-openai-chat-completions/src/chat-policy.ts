import { getPersistentWireRuntime, getWireRuntime, type WireRuntime } from './internal/rust-runtime.ts'

export const chatFinish = { pending: 0, other: 1, length: 2, tools: 3, filter: 4, stop: 5 } as const
export const chatFlush = { none: 0, assistant: 1, userText: 2, userParts: 3, discard: 4 } as const
export const chatPart = { ignored: 0, text: 1, image: 2, call: 3, result: 4 } as const

type StreamPolicy = InstanceType<WireRuntime['ChatStreamPolicy']>

class CompatibilityStreamPolicy {
  private choice: number | undefined
  private index = 0
  private terminal: number = chatFinish.pending

  followChoice(index: number): boolean {
    this.choice ??= index
    return this.choice === index && this.terminal === chatFinish.pending
  }

  nextBlock(): number { return this.index++ }
  finish(reason: string): void { this.terminal = compatibilityFinish(reason) }
  get finishKind(): number { return this.terminal }
}

function compatibilityFinish(reason: string): number {
  switch (reason) {
    case 'stop': return chatFinish.stop
    case 'length': return chatFinish.length
    case 'tool_calls':
    case 'function_call': return chatFinish.tools
    case 'content_filter': return chatFinish.filter
    default: return chatFinish.other
  }
}

export function createChatStreamPolicy(): StreamPolicy {
  const Policy = getPersistentWireRuntime()?.ChatStreamPolicy ?? CompatibilityStreamPolicy
  return new Policy()
}

export function chatMessagePlan(kinds: Uint8Array, assistant: boolean): Uint8Array {
  const rust = getWireRuntime()
  if (rust !== undefined) return rust.chatMessagePlan(kinds, assistant)
  const plan = new Uint8Array(kinds.length + 1)
  let group = 0
  for (const [index, kind] of kinds.entries()) {
    if (kind === chatPart.result) {
      plan[index] = compatibilityFlush(group, assistant)
      group = 0
    } else if (kind !== chatPart.ignored) {
      group |= 1 << kind
    }
  }
  plan[kinds.length] = compatibilityFlush(group, assistant)
  return plan
}

function compatibilityFlush(group: number, assistant: boolean): number {
  if (group === 0) return chatFlush.none
  if (assistant) return chatFlush.assistant
  if ((group & (1 << chatPart.image)) !== 0) return chatFlush.userParts
  return (group & (1 << chatPart.text)) !== 0 ? chatFlush.userText : chatFlush.discard
}

export function chatToolOrder<T>(entries: [number, T][]): [number, T][] {
  const rust = getWireRuntime()
  if (rust === undefined || entries.some(([index]) => Number.isNaN(index))) {
    return entries.sort(([left], [right]) => left - right)
  }
  const positions = rust.chatToolOrder(Float64Array.from(entries, ([index]) => index))
  return Array.from(positions, position => entries[position]!)
}
