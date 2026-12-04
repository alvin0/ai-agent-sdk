import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'
import { utf16StringFromWords, utf16Units } from '../../../primitives/utf16.ts'
import { UNCHANGED_ANSWER_MARKER } from '../../loop/control-text.ts'

export const MarkerTest = {
  prefix: 0, exact: 1, contains: 2, hold: 3, nonemptyPrefix: 4, blank: 5,
} as const
type MarkerTest = typeof MarkerTest[keyof typeof MarkerTest]

function compatibleMarkerCheck(text: string, test: MarkerTest): boolean {
  if (test === MarkerTest.contains) return text.includes(UNCHANGED_ANSWER_MARKER)
  const trimmed = text.trim()
  if (test === MarkerTest.exact) return trimmed === UNCHANGED_ANSWER_MARKER
  if (test === MarkerTest.blank) return trimmed === ''
  const prefix = UNCHANGED_ANSWER_MARKER.startsWith(trimmed)
  if (test === MarkerTest.hold) return prefix || text.trimStart().startsWith(UNCHANGED_ANSWER_MARKER)
  return prefix && (test !== MarkerTest.nonemptyPrefix || trimmed !== '')
}

export function matchesAnswerMarker(text: string, test: MarkerTest): boolean {
  const rust = getRustRuntime()
  if (typeof text === 'string' && rust !== undefined) {
    if (rust.agentMarkerCheckText !== undefined) return rust.agentMarkerCheckText(text, test)
    if (rust.agentMarkerCheck !== undefined) return rust.agentMarkerCheck(utf16Units(text), test)
  }
  return compatibleMarkerCheck(text, test)
}

function markerProjection(text: string, mode: number): Uint16Array | undefined {
  const rust = getRustRuntime()
  if (typeof text !== 'string' || rust === undefined) return undefined
  if (rust.agentMarkerProjectText !== undefined) return rust.agentMarkerProjectText(text, mode)
  return rust.agentMarkerProject?.(utf16Units(text), mode)
}

export function stripAnswerMarker(text: string, trim = false): string {
  const result = markerProjection(text, trim ? 1 : 0)
  if (result !== undefined) return result.length === 0 ? text : utf16StringFromWords(result.subarray(1))
  const stripped = text.replaceAll(UNCHANGED_ANSWER_MARKER, '')
  return trim ? stripped.trim() : stripped
}

export function splitAnswerMarkerDelta(input: string): { safe: string; tail: string } {
  const projected = markerProjection(input, 2)
  if (projected !== undefined) {
    if (projected.length === 0) return { safe: input, tail: '' }
    const end = projected.length - projected[0]!
    return {
      safe: utf16StringFromWords(projected.subarray(1, end)),
      tail: utf16StringFromWords(projected.subarray(end)),
    }
  }
  const text = input.replaceAll(UNCHANGED_ANSWER_MARKER, '')
  let suffix = Math.min(text.length, UNCHANGED_ANSWER_MARKER.length - 1)
  while (suffix > 0 && !UNCHANGED_ANSWER_MARKER.startsWith(text.slice(-suffix))) suffix--
  return suffix === 0 ? { safe: text, tail: '' } : { safe: text.slice(0, -suffix), tail: text.slice(-suffix) }
}
