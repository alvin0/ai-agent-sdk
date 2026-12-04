import { getPersistentWireRuntime, getWireRuntime, type WireRuntime } from './internal/rust-runtime.ts'

export const chatFinish = { pending: 0, other: 1, length: 2, tools: 3, filter: 4, stop: 5 } as const
export const chatFlush = { none: 0, assistant: 1, userText: 2, userParts: 3, discard: 4 } as const
export const chatGroupParts = { text: 1, image: 2, call: 4 } as const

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

let groupActions: {
  readonly runtime: WireRuntime
  readonly plan: WireRuntime['chatMessagePlan']
  readonly actions: Uint8Array
} | undefined

export function chatGroupAction(parts: number, assistant: boolean): number {
  const rust = getWireRuntime()
  if (rust === undefined) return compatibilityFlush(parts, assistant)
  const plan = rust.chatMessagePlan
  if (groupActions?.runtime !== rust || groupActions.plan !== plan) {
    groupActions = { runtime: rust, plan, actions: new Uint8Array(16) }
  }

  // A group's flush depends only on role and presence of text, images and calls.
  const actions = groupActions.actions
  const index = parts | (assistant ? 8 : 0)
  const cached = actions[index]!
  if (cached !== 0) return cached - 1
  const kinds = Uint8Array.of(
    (parts & chatGroupParts.text) === 0 ? 0 : 1,
    (parts & chatGroupParts.image) === 0 ? 0 : 2,
    (parts & chatGroupParts.call) === 0 ? 0 : 3,
  )
  const action = Reflect.apply(plan, rust, [kinds, assistant])[3]!
  actions[index] = action + 1
  return action
}

function compatibilityFlush(group: number, assistant: boolean): number {
  if (group === 0) return chatFlush.none
  if (assistant) return chatFlush.assistant
  if ((group & chatGroupParts.image) !== 0) return chatFlush.userParts
  return (group & chatGroupParts.text) !== 0 ? chatFlush.userText : chatFlush.discard
}

export function chatToolOrder<T>(entries: [number, T][]): [number, T][] {
  const rust = getWireRuntime()
  if (rust === undefined || entries.some(([index]) => Number.isNaN(index))) {
    return entries.sort(([left], [right]) => left - right)
  }
  const positions = rust.chatToolOrder(Float64Array.from(entries, ([index]) => index))
  return Array.from(positions, position => entries[position]!)
}
