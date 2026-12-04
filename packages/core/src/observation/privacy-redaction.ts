import { getRustRuntime } from '../internal/rust-runtime/index.ts'
import type { ObservationRedactionScanner } from '../internal/rust-runtime/text-policy.ts'

const WINDOW_UNITS = 8_192
const SPACE_SEPARATOR_SEARCH_UNITS = 128
// Leave the longest Rust credential label (19 UTF-16 units) and its word boundary.
const CREDENTIAL_CONTEXT_UNITS = 20
const credentialTrigger = /bearer|[:=]/i
// This filter locates possible credentials. Rust confirms matches and owns all edit ranges.
const credentialStart = /bearer|(?:[oe]n|e[yt]|rd)\s*[:=]/gi
const stringPrototype = String.prototype
const regexpPrototype = RegExp.prototype
const regexpConstructor = RegExp
const stringReplace = stringPrototype.replace
const regexpReplace = regexpPrototype[Symbol.replace]
const regexpExec = regexpPrototype.exec
const charCodeAt = stringPrototype.charCodeAt
const slice = stringPrototype.slice
const descriptor = Reflect.getOwnPropertyDescriptor
const intrinsicExec = isIntrinsic(regexpExec, 'exec')
const intrinsicIndexOf = captureIndexOf()

type ScannerConstructor = new (named: boolean) => ObservationRedactionScanner
interface CredentialGap { leftEnd: number; rightStart: number }

function captureIndexOf(): String['indexOf'] | undefined {
  const method = descriptor(stringPrototype, 'indexOf')?.value
  return typeof method === 'function' && isIntrinsic(method, 'indexOf') ? method : undefined
}

function isIntrinsic(method: unknown, name: string): boolean {
  try {
    return Function.prototype.toString.call(method) === `function ${name}() { [native code] }`
  } catch { return false }
}

function supportsRedactionWindows(): boolean {
  return descriptor(globalThis, 'RegExp')?.value === regexpConstructor
    && descriptor(stringPrototype, 'replace')?.value === stringReplace
    && descriptor(regexpPrototype, Symbol.replace)?.value === regexpReplace
    && descriptor(regexpPrototype, 'exec')?.value === regexpExec
}

function scanWindow(
  value: string, buffer: Uint16Array, offset: number, scanner: ObservationRedactionScanner,
): Float64Array {
  const length = Math.min(buffer.length, value.length - offset)
  const end = offset + length
  const finalWindow = end === value.length
  if (scanner.scanText !== undefined) return scanner.scanText(slice.call(value, offset, end), finalWindow)
  for (let index = 0; index < length; index++) buffer[index] = charCodeAt.call(value, offset + index)
  return scanner.scan(buffer.subarray(0, length), finalWindow)
}

function applyPass(
  value: string, buffer: Uint16Array, scanner: ObservationRedactionScanner,
  { replacement, start }: { replacement: string; start: number },
): string {
  const parts: string[] = []
  let offset = start
  let copied = 0
  try {
    while (offset < value.length) {
      const edits = scanWindow(value, buffer, offset, scanner)
      offset += edits[0]!
      for (let index = 1; index < edits.length; index += 2) {
        parts.push(slice.call(value, copied, start + edits[index]!), replacement)
        copied = start + edits[index + 1]!
      }
    }
  } finally { scanner.free?.() }
  if (parts.length === 0) return value
  parts.push(slice.call(value, copied))
  return parts.join('')
}

function findCredentialStart(value: string, from: number): RegExpExecArray | null {
  credentialStart.lastIndex = from
  return regexpExec.call(credentialStart, value)
}

function firstSeparator(value: string, indexOf: String['indexOf']): number {
  const comma = indexOf.call(value, ',')
  const semicolon = indexOf.call(value, ';')
  if (comma < 0) return semicolon
  if (semicolon < 0) return comma
  return comma < semicolon ? comma : semicolon
}

function isAsciiLetter(unit: string | undefined): boolean {
  if (unit === undefined) return false
  return (unit >= 'A' && unit <= 'Z') || (unit >= 'a' && unit <= 'z')
}

function isShortWord(value: string, first: number, last: number): boolean {
  const length = last - first
  if (length < 1 || length >= 6) return false
  for (let index = first; index < last; index++) {
    if (!isAsciiLetter(value[index])) return false
  }
  return true
}

function findSpaceSeparator(value: string, indexOf: String['indexOf']): number {
  let previous = indexOf.call(value, ' ')
  while (previous >= 0) {
    const current = indexOf.call(value, ' ', previous + 1)
    if (current < 0) return -1
    if (isShortWord(value, previous + 1, current) && isAsciiLetter(value[current + 1])) return current
    previous = current
  }
  return -1
}

function findCredentialGap(value: string, firstCandidate: number): CredentialGap | undefined {
  if (intrinsicIndexOf === undefined) return undefined
  const head = slice.call(value, firstCandidate, WINDOW_UNITS)
  const punctuation = firstSeparator(head, intrinsicIndexOf)
  // A short space-delimited word cannot start Bearer. Any incoming value ends on
  // its trailing space, and the following letter cannot be an assignment delimiter.
  const separator = punctuation >= 0
    ? punctuation
    : findSpaceSeparator(slice.call(head, 0, SPACE_SEPARATOR_SEARCH_UNITS), intrinsicIndexOf)
  if (separator < 0) return undefined
  const leftEnd = firstCandidate + separator + 1
  const nextCandidate = findCredentialStart(value, leftEnd)
  if (nextCandidate === null) return { leftEnd, rightStart: value.length }
  // A successful second probe updates the legacy RegExp match properties.
  findCredentialStart(value, 0)
  const rightStart = nextCandidate.index - CREDENTIAL_CONTEXT_UNITS
  return rightStart - leftEnd >= WINDOW_UNITS ? { leftEnd, rightStart } : undefined
}

function redactRange(value: string, buffer: Uint16Array, Scanner: ScannerConstructor, start: number): string {
  const bearerPass = applyPass(value, buffer, new Scanner(false), { replacement: ' [REDACTED]', start })
  return applyPass(bearerPass, buffer, new Scanner(true), { replacement: '=[REDACTED]', start })
}

function redactAroundGap(
  value: string, { leftEnd, rightStart }: CredentialGap,
  { buffer, Scanner, start }: { buffer: Uint16Array; Scanner: ScannerConstructor; start: number },
): string {
  const left = slice.call(value, 0, leftEnd)
  const redactedLeft = redactRange(left, buffer, Scanner, start)
  if (rightStart === value.length) return redactedLeft === left ? value : redactedLeft + slice.call(value, leftEnd)
  const right = slice.call(value, rightStart)
  const redactedRight = redactRange(right, buffer, Scanner, 0)
  if (redactedLeft === left && redactedRight === right) return value
  return redactedLeft + slice.call(value, leftEnd, rightStart) + redactedRight
}

export function redactObservationStringInWindows(value: string): string | undefined {
  const Scanner = getRustRuntime()?.ObservationRedactionScanner
  if (Scanner === undefined || !supportsRedactionWindows()) return undefined
  let start = 0
  let gap: CredentialGap | undefined
  if (intrinsicExec) {
    if (regexpExec.call(credentialTrigger, value) === null) return value
    const candidate = findCredentialStart(value, 0)
    if (candidate === null) return value
    if (candidate.index > CREDENTIAL_CONTEXT_UNITS) start = candidate.index - CREDENTIAL_CONTEXT_UNITS
    if (candidate.index < WINDOW_UNITS) gap = findCredentialGap(value, candidate.index)
  }
  const buffer = new Uint16Array(WINDOW_UNITS)
  return gap === undefined
    ? redactRange(value, buffer, Scanner, start)
    : redactAroundGap(value, gap, { buffer, Scanner, start })
}
