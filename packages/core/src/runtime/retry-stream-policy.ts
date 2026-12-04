import type { ModelFailure } from '../errors/failure.ts'
import {
  getPersistentRustRuntime, getRustRuntime, rustRuntimeBackend, type RustRuntime,
} from '../internal/rust-runtime/index.ts'
import type { StreamChunk } from '../stream/chunk.ts'

export const EMPTY_RETRY_READ = Symbol('empty retry read')

export const RETRY_READ_ACTION = {
  empty: 0, retryError: 1, forward: 2, inspectPrefix: 3, replayPrefix: 4,
} as const

type RetryRead = StreamChunk | typeof EMPTY_RETRY_READ
type ErrorFinish = Extract<StreamChunk, { type: 'finish' }> & {
  reason: { kind: 'error'; failure: ModelFailure }
}

export function retryReadValue(next: IteratorResult<StreamChunk>): RetryRead {
  return next.done === true ? EMPTY_RETRY_READ : next.value
}

export function readRetryAction(chunk: RetryRead, capEnabled: boolean, buffered: boolean): number {
  const kind = chunk === EMPTY_RETRY_READ ? 0 : classifyFirstChunk(chunk)
  const runtime = getRustRuntime()
  return (runtime === undefined ? undefined : rustReadAction(runtime, kind, capEnabled, buffered))
    ?? compatibleReadAction(kind, capEnabled, buffered)
}

let openingCache: {
  readonly runtime: RustRuntime
  readonly decide: RustRuntime['retryAttemptOpening']
  readonly actions: Uint8Array
} | undefined

function rustReadAction(runtime: RustRuntime, kind: number, capEnabled: boolean, buffered: boolean): number {
  const decide = runtime.retryAttemptOpening
  if (openingCache?.runtime !== runtime || openingCache.decide !== decide) {
    openingCache = { runtime, decide, actions: new Uint8Array(12) }
  }
  // Rust returns five actions numbered from zero. Store action + 1 so zero means uncached.
  const actions = openingCache.actions
  const index = kind + (capEnabled ? 3 : 0) + (buffered ? 6 : 0)
  const cached = actions[index]!
  if (cached !== 0) return cached - 1
  const action = Reflect.apply(decide, runtime, [kind, capEnabled, buffered])
  actions[index] = action + 1
  return action
}

function classifyFirstChunk(chunk: StreamChunk): number {
  return chunk.type === 'finish' && chunk.reason.kind === 'error' ? 1 : 2
}

function compatibleReadAction(kind: number, capEnabled: boolean, buffered: boolean): number {
  if (kind === 0) return buffered ? RETRY_READ_ACTION.replayPrefix : RETRY_READ_ACTION.empty
  if (kind === 1) return RETRY_READ_ACTION.retryError
  return capEnabled ? RETRY_READ_ACTION.inspectPrefix : RETRY_READ_ACTION.forward
}

// This read deliberately happens after the caller has awaited teardown.
export function retryFinishFailure(chunk: StreamChunk): ModelFailure {
  return (chunk as ErrorFinish).reason.failure
}

interface PrefixAdmission {
  hold(chunk: StreamChunk): boolean
  release(): void
}

export function reasoningPrefix(cap: number): PrefixAdmission {
  // A consumer may abandon the generator while a provisional event is yielded.
  const Binding = getPersistentRustRuntime()?.RetryReasoningPrefix
  if (Binding === undefined) return compatiblePrefix(cap)
  const prefix = new Binding(cap)
  const indexes = new Map<number, number>()
  const method: unknown = rustRuntimeBackend() === 'native'
    ? Object.getOwnPropertyDescriptor(Binding.prototype, 'holdDelta')?.value
    : undefined
  return {
    hold: typeof method !== 'function'
      ? chunk => prefix.hold(fact => readPrefixFact(chunk, indexes, fact))
      : bindPrefixHold(prefix, method as () => boolean, indexes),
    release: () => prefix.free?.(),
  }
}

function bindPrefixHold(
  prefix: InstanceType<RustRuntime['RetryReasoningPrefix']>,
  holdDelta: () => boolean,
  indexes: Map<number, number>,
): PrefixAdmission['hold'] {
  let holding = false
  let directHold: (() => boolean) | undefined
  return chunk => {
    // A nested read must hit the same binding borrow error before reading its chunk.
    if (holding) return prefix.hold(() => Number(prefix.hold(() => 0)))
    holding = true
    try {
      if (chunk.type === 'reasoning-delta') return (directHold ??= holdDelta.bind(prefix))()
      return prefix.hold(fact => fact === 0 ? 0 : readPrefixFact(chunk, indexes, fact))
    } finally {
      holding = false
    }
  }
}

function readPrefixFact(chunk: StreamChunk, indexes: Map<number, number>, fact: number): number {
  if (fact === 0) return Number(chunk.type === 'reasoning-delta')
  if (fact === 1) return Number(chunk.type === 'block-start' && chunk.blockType === 'reasoning')
  if (fact === 2) return Number(chunk.type === 'block-end')
  if (fact === 3) return Number((chunk as Extract<StreamChunk, { type: 'block-end' }>).block.type === 'reasoning')
  return internIndex(indexes, (chunk as Extract<StreamChunk, { index: number }>).index)
}

function internIndex(indexes: Map<number, number>, index: number): number {
  const previous = indexes.get(index)
  if (previous !== undefined) return previous
  const id = indexes.size + 1
  indexes.set(index, id)
  return id
}

function compatiblePrefix(cap: number): PrefixAdmission {
  const reasoningBlocks = new Set<number>()
  let held = 0
  return {
    hold: chunk => {
      const hold = isReasoningChunk(chunk, reasoningBlocks) && held < cap
      if (hold) held++
      return hold
    },
    release: () => undefined,
  }
}

function isReasoningChunk(chunk: StreamChunk, reasoningBlocks: Set<number>): boolean {
  if (chunk.type === 'reasoning-delta') return true
  if (chunk.type === 'block-start' && chunk.blockType === 'reasoning') {
    reasoningBlocks.add(chunk.index)
    return true
  }
  return chunk.type === 'block-end' && (chunk.block.type === 'reasoning' || reasoningBlocks.has(chunk.index))
}

