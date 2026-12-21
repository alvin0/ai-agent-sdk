import type { ToolCallRequest } from '../../tool/pipeline-contract.ts'
import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../../primitives/utf16.ts'

export type ToolSuffixCycle = { readonly period: number; readonly repetitions: number }
export function repeatKey(call: ToolCallRequest): string {
  // This is a heuristic guard, not a semantic JSON comparator. Keeping the
  // provider's bounded raw arguments avoids recursively normalizing a deeply
  // nested payload and turning repeat detection into a stack-exhaustion vector.
  return `${call.toolName}:${jsonTextFingerprint(call.rawArguments.trim())}`
}
export function jsonTextFingerprint(value: string): string {
  const runtime = requireRustRuntime()
  return runtime.toolArgumentFingerprintText?.(value) ?? runtime.toolArgumentFingerprint(utf16Units(value))
}
