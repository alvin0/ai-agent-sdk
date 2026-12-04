import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'
import { TOOL_ERROR_CODES, ToolError } from './errors.ts'
import { jsonErrorOffset } from './json-error-offset.ts'

/** Host policy for tools that write complete workspace file contents. */
export interface JsonWriteGuardOptions {
  /** Validate .json writes with JSON.parse before writing. Defaults to true. */
  readonly validateJsonWrites?: boolean
}

/**
 * Validate the complete post-write/edit text before any filesystem mutation.
 * One leading BOM is tolerated; accepted text is never modified or reserialized.
 * Hosts retain ownership of paths, authorization, size limits and the actual write.
 * @param path - Host-resolved target file path (including symlink resolution when
 * supported), used for suffix matching and diagnostics. Terminal separator/dot
 * segments, Windows trailing dots/spaces and NTFS streams are stripped for suffix
 * detection on every host OS; authorization remains host-owned.
 * @param content - Complete proposed file content, including all edits.
 * @param options - Host opt-out for intentionally incomplete JSON files.
 */
export function validateJsonFileContent(
  path: string, content: string, options?: JsonWriteGuardOptions | null,
): void {
  const target = jsonSuffixTarget(path)
  if (options?.validateJsonWrites === false || !/\.json$/iu.test(target)) return
  const bom = content.startsWith('\uFEFF') ? 1 : 0
  const text = content.slice(bom)
  try { JSON.parse(text) }
  catch (error) {
    const message = error instanceof Error ? error.message : String(error)
    const position = /\bat position (\d+)(?: \(line \d+ column \d+\))?$/u.exec(message)
    const reported = position === null ? undefined : Number(position[1])
    const { line, column, start, end } = diagnosticLocation(content, text, bom, reported)
    const excerpt = JSON.stringify(content.slice(start, end))
    // Native messages can embed source snippets. Keep those bounded too.
    const reason = message.slice(0, 160)
    throw ToolError.respondToModel(
      `Invalid JSON in ${JSON.stringify(target.slice(0, 200))}: ${reason}; line ${line}, column ${column}. `
      + `Near: ${excerpt}. Fix the JSON and retry; no file was written.`,
      TOOL_ERROR_CODES.INVALID_ARGUMENTS,
    )
  }
}

const indexOf = String.prototype.indexOf
const charCodeAt = String.prototype.charCodeAt
const slice = String.prototype.slice
const regexpExec = RegExp.prototype.exec
const originalNumber = Number

function usesOriginalDiagnosticIntrinsics(): boolean {
  return Number === originalNumber
    && Reflect.getOwnPropertyDescriptor(String.prototype, 'indexOf')?.value === indexOf
    && Reflect.getOwnPropertyDescriptor(String.prototype, 'charCodeAt')?.value === charCodeAt
    && Reflect.getOwnPropertyDescriptor(String.prototype, 'slice')?.value === slice
    && Reflect.getOwnPropertyDescriptor(RegExp.prototype, 'exec')?.value === regexpExec
}

function rustDiagnosticLocation(
  content: string, text: string, bom: number, reported: number | undefined,
): Float64Array | undefined {
  const runtime = getRustRuntime()
  if (runtime === undefined || typeof content !== 'string' || typeof text !== 'string'
    || !usesOriginalDiagnosticIntrinsics()) return undefined
  const reportedOffset = reported ?? Number.NaN
  return runtime.jsonWriteLocationText?.(content, bom === 1, reportedOffset)
    ?? runtime.jsonWriteLocation?.(utf16Units(content), bom === 1, reportedOffset)
}

function diagnosticLocation(
  content: string, text: string, bom: number, reported: number | undefined,
): { line: number; column: number; start: number; end: number } {
  const location = rustDiagnosticLocation(content, text, bom, reported)
  if (location?.length === 4) {
    return { line: location[0]!, column: location[1]!, start: location[2]!, end: location[3]! }
  }
  const offset = (reported === undefined ? jsonErrorOffset(text) : reported) + bom
  const { line, column } = lineColumn(content, offset)
  const start = codePointBoundary(content, Math.max(0, Math.min(offset - 40, content.length - 80)))
  return { line, column, start, end: codePointBoundary(content, start + 80) }
}

/** Count lines without materializing a split of a possibly large file. */
function lineColumn(content: string, offset: number): { line: number; column: number } {
  let line = 1
  let lineStart = 0
  for (let index = content.indexOf('\n'); index >= 0 && index < offset; index = content.indexOf('\n', index + 1)) {
    line++
    lineStart = index + 1
  }
  return { line, column: offset - lineStart + 1 }
}

/** Move an excerpt boundary off the low half of a surrogate pair. */
function codePointBoundary(content: string, index: number): number {
  const code = content.charCodeAt(index)
  const previous = content.charCodeAt(index - 1)
  return code >= 0xdc00 && code <= 0xdfff && previous >= 0xd800 && previous <= 0xdbff ? index - 1 : index
}

function jsonSuffixTarget(path: string): string {
  const target = trimTerminalSegments(path)
  const segmentStart = Math.max(target.lastIndexOf('/'), target.lastIndexOf('\\')) + 1
  // A drive-relative path (C:x.json) has a drive colon, not a stream colon.
  const start = segmentStart === 0 && /^[a-z]:/iu.test(target) ? 2 : segmentStart
  const stream = target.indexOf(':', start)
  let end = stream < 0 ? target.length : stream
  while (end > start && (target[end - 1] === '.' || target[end - 1] === ' ')) end--
  return target.slice(0, end)
}

function trimTerminalSegments(path: string): string {
  let end = path.length
  while (end > 0) {
    if (isSeparator(path[end - 1])) end--
    else if (path[end - 1] === '.' && isSeparator(path[end - 2])) end -= 2
    else break
  }
  return path.slice(0, end)
}

function isSeparator(character: string | undefined): boolean {
  return character === '/' || character === '\\'
}
