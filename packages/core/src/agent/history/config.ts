import { captureFailure } from '../../internal/rust-host/session-bindings.ts'
import { requireAgentRuntime } from '../../internal/rust-host/agent-policy.ts'
import { type HistoryLimits, type ResolvedHistoryLimits } from './types.ts'

const INLINE_BYTE_COUNT_LIMIT = 2_048
const inlineUtf8 = new Uint8Array(INLINE_BYTE_COUNT_LIMIT * 3)
let encoder: TextEncoder | undefined

export function resolveHistoryLimits(input: HistoryLimits): ResolvedHistoryLimits {
  return requireAgentRuntime().coreJsGlue('c1cPolicy', ['historyLimits', input]) as ResolvedHistoryLimits
}

export function serializedHistory(value: unknown): string {
  let json: string | undefined
  try { json = JSON.stringify(value) }
  catch (cause: unknown) { captureFailure(false, undefined, { cause }) }
  return json ?? captureFailure(false)
}

export function serializedBytes(value: unknown): number {
  return historyByteLength(serializedHistory(value))
}

export function historyByteLength(json: string): number {
  // Capture byte lengths alongside the host's JSON serialization so history
  // batches can pass just their sizes to Rust for admission.
  encoder ??= new TextEncoder()
  return json.length <= INLINE_BYTE_COUNT_LIMIT
    ? encoder.encodeInto(json, inlineUtf8).written
    : encoder.encode(json).byteLength
}
