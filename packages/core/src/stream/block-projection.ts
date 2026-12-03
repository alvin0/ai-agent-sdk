import { getRustRuntime } from '../internal/rust-runtime/index.ts'

export const BlockProjection = { Truncated: 0, CanonicalText: 1, Interrupted: 2,
  RoundTextPhases: 3, PreferredText: 4 } as const
export const BeforeNativeCall = 3
export const CommentaryPhase = 3
export const RoundPhasePolicy = { default: 0, allCommentary: 1, includeBoundary: 2 } as const
const BlockKind = { Text: 1, Reasoning: 2, ToolCall: 3, NativeToolCall: 4 } as const

type Projection = typeof BlockProjection[keyof typeof BlockProjection]

export function planBlockProjection<Value>(
  values: readonly Value[], kindOf: (value: Value) => string, projection: Projection,
): Uint8Array | undefined {
  const binding = getRustRuntime()
  if (binding === undefined) return undefined
  const kinds = new Uint8Array(values.length)
  let position = 0
  for (const value of values) kinds[position++] = kindCode(kindOf(value))
  return binding.projectStreamBlocks(kinds, projection)
}

export function planCanonicalText(
  blockCount: number, lastNative: number, selected: readonly number[],
): Uint8Array | undefined {
  const binding = getRustRuntime()
  if (binding === undefined) return undefined
  const kinds = new Uint8Array(blockCount)
  for (const position of selected) kinds[position] = BlockKind.Text
  // This position can also be present in selected if a getter changed its tag.
  // The host retains that text and only reads the BeforeNativeCall flag.
  kinds[lastNative] = BlockKind.NativeToolCall
  return binding.projectStreamBlocks(kinds, BlockProjection.CanonicalText)
}

/** Plan positions before any mutable block tag, phase or spread is observed. */
export function planRoundTextPhases(length: number, boundary: number, policy: number): Uint8Array | undefined {
  const binding = getRustRuntime()
  if (binding === undefined || length === 0) return undefined
  const words = new Uint8Array(length + 1)
  words[0] = policy
  if (boundary >= 0) words[boundary + 1] = BlockKind.NativeToolCall
  return binding.projectStreamBlocks(words, BlockProjection.RoundTextPhases)
}

export function planPreferredText<Value>(
  texts: readonly Value[], isFinal: (value: Value) => boolean,
): Uint8Array | undefined {
  const binding = getRustRuntime()
  if (binding === undefined || texts.length === 0) return undefined
  const flags = Uint8Array.from(texts, value => Number(isFinal(value)))
  return binding.projectStreamBlocks(flags, BlockProjection.PreferredText)
}

function kindCode(kind: string): number {
  switch (kind) {
    case 'text': return BlockKind.Text
    case 'reasoning': return BlockKind.Reasoning
    case 'tool-call': return BlockKind.ToolCall
    case 'native-tool-call': return BlockKind.NativeToolCall
    default: return 0
  }
}

