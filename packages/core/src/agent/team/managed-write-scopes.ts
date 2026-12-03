import { nonEmpty } from './managed-validation.ts'
import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'

export function normalizeWriteScope(value: unknown): string {
  const text = nonEmpty(value, 'worker write scope').trim()
  const rust = getRustRuntime()
  if (rust === undefined) return compatibilityScope(text)
  try {
    return fromCodeUnits(rust.normalizeWriteScope(utf16Units(text)))
  } catch (error: unknown) {
    throw new TypeError(error instanceof Error ? error.message : String(error))
  }
}

function fromCodeUnits(units: Uint16Array): string {
  let text = ''
  for (let index = 0; index < units.length; index += 4096) {
    text += String.fromCharCode(...units.subarray(index, index + 4096))
  }
  return text
}

function compatibilityScope(raw: string): string {
  const text = raw.split('\\').join('/')
  if (text.startsWith('/') || /^[a-zA-Z]:/.test(text)) {
    throw new TypeError('a worker write scope must be workspace-relative')
  }
  const parts: string[] = []
  for (const part of text.split('/')) {
    if (part === '' || part === '.') continue
    if (part === '..') {
      if (parts.length === 0) throw new TypeError('a worker write scope must not escape the workspace')
      parts.pop()
    } else parts.push(part)
  }
  if (parts.length === 0) {
    throw new TypeError('a worker write scope must name a file or directory, not the whole workspace')
  }
  return parts.join('/')
}

/** Whether two normalized scopes cover any of the same files. */
export function scopesOverlap(left: string, right: string): boolean {
  return left === right || left.startsWith(`${right}/`) || right.startsWith(`${left}/`)
}

interface ScopeConflictCheck {
  all(other: readonly string[]): readonly string[]
  any(other: readonly string[]): boolean
}

export function prepareScopeConflicts(writes: readonly string[]): ScopeConflictCheck {
  const compatibility = compatibilityConflicts(writes)
  const rust = getRustRuntime()
  if (rust === undefined || inexactStrings(writes)) return compatibility
  const own = packScopes(writes)
  return {
    all(other) {
      if (inexactStrings(other)) return compatibility.all(other)
      return Array.from(rust.conflictingWriteScopes(own, packScopes(other)), index => writes[index]!)
    },
    any(other) {
      if (inexactStrings(other)) return compatibility.any(other)
      return rust.conflictingWriteScopes(own, packScopes(other)).length > 0
    },
  }
}

function inexactStrings(scopes: readonly string[]): boolean {
  return scopes.some(scope => typeof scope !== 'string')
}

function compatibilityConflicts(writes: readonly string[]): ScopeConflictCheck {
  return {
    all: other => writes.filter(mine => other.some(theirs => scopesOverlap(mine, theirs))),
    any: other => writes.some(mine => other.some(theirs => scopesOverlap(mine, theirs))),
  }
}

function packScopes(scopes: readonly string[]): Uint32Array {
  const packed = new Uint32Array(scopes.reduce((total, scope) => total + scope.length + 1, 0))
  let offset = 0
  for (const scope of scopes) {
    packed[offset++] = scope.length
    for (let i = 0; i < scope.length; i++) packed[offset++] = scope.charCodeAt(i)
  }
  return packed
}
