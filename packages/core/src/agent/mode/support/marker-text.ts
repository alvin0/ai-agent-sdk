import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'
import { utf16StringFromWords, utf16Units } from '../../../primitives/utf16.ts'

export const MarkerTest = {
  prefix: 0, exact: 1, contains: 2, hold: 3, nonemptyPrefix: 4, blank: 5,
} as const
type MarkerTest = typeof MarkerTest[keyof typeof MarkerTest]

export function matchesAnswerMarker(text: string, test: MarkerTest): boolean {
  const rust = requireRustRuntime()
  return rust.agentMarkerCheckText?.(text, test) ?? rust.agentMarkerCheck(utf16Units(text), test)
}

function markerProjection(text: string, mode: number): Uint16Array {
  const rust = requireRustRuntime()
  return rust.agentMarkerProjectText?.(text, mode) ?? rust.agentMarkerProject(utf16Units(text), mode)
}

export function stripAnswerMarker(text: string, trim = false): string {
  const result = markerProjection(text, trim ? 1 : 0)
  return result.length === 0 ? text : utf16StringFromWords(result.subarray(1))
}
