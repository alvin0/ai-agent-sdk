import { getRustRuntime } from '../internal/rust-runtime/index.ts'

export const BlockProjection = { Truncated: 0, Interrupted: 2 } as const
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

/** Plan positions before any mutable block tag, phase or spread is observed. */
export function roundCommentaryEnd(length: number, boundary: number, policy: number): number {
  const binding = getRustRuntime()
  if (binding !== undefined) return binding.roundCommentaryEnd(length, boundary + 1, policy)
  if (policy === RoundPhasePolicy.allCommentary) return length
  return Math.max(0, boundary + Number(policy === RoundPhasePolicy.includeBoundary))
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

