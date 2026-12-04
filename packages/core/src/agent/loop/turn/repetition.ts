import type { ToolCallRequest } from '../../tool/pipeline.ts'
import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../../primitives/utf16.ts'

type Repeat = { readonly key: string; readonly count: number }
type ToolSuffixCycle = { readonly period: number; readonly repetitions: number }
type RepeatAdmission = {
  readonly any: boolean
  readonly flags?: Uint8Array
  readonly counts?: readonly number[] | Float64Array
}

const descriptor = Object.getOwnPropertyDescriptor
const getPrototype = Object.getPrototypeOf
const repeatIntrinsics = captureRepeatIntrinsics()

function captureRepeatIntrinsics() {
  try {
    const constructor: unknown = descriptor(globalThis, 'Float64Array')?.value
    if (typeof constructor !== 'function'
      || Function.prototype.toString.call(constructor) !== 'function Float64Array() { [native code] }') return
    const prototype = constructor.prototype as object
    const shared: object | null = getPrototype(prototype)
    if (shared === null) return
    const some: unknown = descriptor(shared, 'some')?.value
    if (typeof some === 'function' && Function.prototype.toString.call(some) === 'function some() { [native code] }') {
      return { constructor, prototype, shared, some }
    }
  } catch { /* Use the count path for modified host intrinsics. */ }
  return undefined
}

function usesNativeRepeatSome(): boolean {
  if (repeatIntrinsics === undefined) return false
  const { constructor, prototype, shared, some } = repeatIntrinsics
  return descriptor(globalThis, 'Float64Array')?.value === constructor && getPrototype(prototype) === shared
    && descriptor(prototype, 'some') === undefined && descriptor(shared, 'some')?.value === some
}

export function repeatKey(call: ToolCallRequest): string {
  // This is a heuristic guard, not a semantic JSON comparator. Keeping the
  // provider's bounded raw arguments avoids recursively normalizing a deeply
  // nested payload and turning repeat detection into a stack-exhaustion vector.
  return `${call.toolName}:${jsonTextFingerprint(call.rawArguments.trim())}`
}
function projectToolRepeats(
  keys: readonly string[], previous: Repeat | undefined,
): readonly number[] | Float64Array {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.projectToolRepeats(intern([previous?.key, ...keys]), previous?.count ?? 0)
  let last = previous
  return keys.map(key => {
    const count = last?.key === key ? last.count + 1 : 1
    last = { key, count }
    return count
  })
}

export function planRepeatAdmission(
  keys: readonly string[], previous: Repeat | undefined, limit: number,
): RepeatAdmission {
  const runtime = getRustRuntime()
  if (runtime?.planToolRepeatLimit !== undefined && usesNativeRepeatSome()) {
    const flags = runtime.planToolRepeatLimit(intern([previous?.key, ...keys]), previous?.count ?? 0, limit)
    return { any: flags[0] === 1, flags }
  }
  const counts = projectToolRepeats(keys, previous)
  return { any: counts.some(count => count >= limit), counts }
}

export function repeatedSuffixCycle(
  steps: readonly string[], maxPeriod: number,
): ToolSuffixCycle | undefined {
  const runtime = getRustRuntime()
  if (steps.length < 2) return undefined
  if (runtime === undefined) return compatibilitySuffixCycle(steps, maxPeriod)
  const [period, repetitions] = runtime.repeatedToolSuffixCycle(intern(steps), maxPeriod)
  return period === undefined || repetitions === undefined ? undefined : { period, repetitions }
}

function intern(keys: readonly (string | undefined)[]): Uint32Array {
  const ids = new Map<string, number>()
  return Uint32Array.from(keys, key => {
    if (key === undefined) return 0
    const existing = ids.get(key)
    if (existing !== undefined) return existing
    const id = ids.size + 1
    ids.set(key, id)
    return id
  })
}

function compatibilitySuffixCycle(steps: readonly string[], maxPeriod: number): ToolSuffixCycle | undefined {
  const maximum = Math.min(maxPeriod, Math.floor(steps.length / 2))
  let best: ToolSuffixCycle | undefined
  for (let period = 1; period <= maximum; period++) {
    const repetitions = suffixRepetitions(steps, period)
    if (repetitions >= 2 && (best === undefined || repetitions > best.repetitions)) {
      best = { period, repetitions }
    }
  }
  return best
}

function suffixRepetitions(steps: readonly string[], period: number): number {
  let repetitions = 1
  while ((repetitions + 1) * period <= steps.length) {
    const rightStart = steps.length - period
    const leftStart = rightStart - repetitions * period
    if (!sameSlice(steps, leftStart, rightStart, period)) break
    repetitions++
  }
  return repetitions
}

function sameSlice(steps: readonly string[], left: number, right: number, length: number): boolean {
  for (let offset = 0; offset < length; offset++) {
    if (steps[left + offset] !== steps[right + offset]) return false
  }
  return true
}
export function jsonTextFingerprint(value: string): string {
  const runtime = getRustRuntime()
  if (runtime === undefined) return compatibilityFingerprint(value)
  return runtime.toolArgumentFingerprintText?.(value) ?? runtime.toolArgumentFingerprint(utf16Units(value))
}

function compatibilityFingerprint(value: string): string {
  let first = 0x811c9dc5
  let second = 0x9e3779b9
  let length = 0
  let quoted = false
  let escaped = false
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index)
    if (!quoted && (code === 0x20 || code === 0x09 || code === 0x0a || code === 0x0d)) continue
    length++
    first = Math.imul(first ^ code, 0x01000193)
    second = Math.imul(second ^ (code + length), 0x85ebca6b)
    const state = quoteState(code, quoted, escaped)
    quoted = state.quoted
    escaped = state.escaped
  }
  return `${length.toString(36)}:${(first >>> 0).toString(36)}:${(second >>> 0).toString(36)}`
}

function quoteState(code: number, quoted: boolean, escaped: boolean): { quoted: boolean; escaped: boolean } {
  if (!quoted) return { quoted: code === 0x22, escaped: false }
  if (escaped) return { quoted: true, escaped: false }
  if (code === 0x5c) return { quoted: true, escaped: true }
  return { quoted: code !== 0x22, escaped: false }
}
