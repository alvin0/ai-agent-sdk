import { getWireRuntime } from './internal/rust-runtime.ts'

export const DELTA = { text: 1, annotations: 2, signature: 3, summary: 4, arguments: 5 } as const
export const FINISH = { stop: 0, failed: 1, cancelled: 2, toolCalls: 3, maxTokens: 4 } as const

export const STEP = { text: 1, reasoning: 2, 'tool-call': 3 } as const
export type StepKind = keyof typeof STEP

export function stepKind(type: unknown): StepKind | undefined {
  if (typeof type !== 'string') return undefined
  const rust = getWireRuntime()
  const kind = rust === undefined ? compatibilityStepKind(type) : rust.geminiStepKind(type)
  return ([undefined, 'text', 'reasoning', 'tool-call'] as const)[kind]
}

function compatibilityStepKind(type: string): number {
  if (type === 'model_output') return STEP.text
  if (type === 'thought') return STEP.reasoning
  if (type === 'function_call') return STEP['tool-call']
  return 0
}

export function deltaAction(kind: StepKind, type: unknown): number {
  if (typeof type !== 'string') return 0
  const rust = getWireRuntime()
  if (rust !== undefined) return rust.geminiDeltaAction(STEP[kind], type)
  return compatibilityDeltaAction(kind, type)
}

function compatibilityDeltaAction(kind: StepKind, type: string): number {
  if (kind === 'text') {
    if (type === 'text') return DELTA.text
    if (type === 'text_annotation_delta') return DELTA.annotations
  } else if (kind === 'reasoning') {
    if (type === 'thought_signature') return DELTA.signature
    if (type === 'thought_summary') return DELTA.summary
  } else if (type === 'arguments_delta') return DELTA.arguments
  return 0
}
