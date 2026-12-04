import { getRustRuntime } from '../internal/rust-runtime/index.ts'
import { utf16StringFromWords, utf16Units } from '../primitives/utf16.ts'
import type { EmbeddingPostProcessing, EmbeddingProfile, EmbeddingSpaceId } from './profile.ts'

type Part = { readonly value: string; readonly deferred: boolean }
type Parts = { readonly fields: readonly Part[]; readonly postRevision: boolean }

const stringPrototype = String.prototype
const regexpPrototype = RegExp.prototype
const arrayPrototype = Array.prototype
const descriptor = Object.getOwnPropertyDescriptor
const fromCharCode = String.fromCharCode
const symbolIterator = Symbol.iterator

function method(prototype: object, key: PropertyKey): unknown { return descriptor(prototype, key)?.value }
function getter(prototype: object, key: PropertyKey): unknown { return descriptor(prototype, key)?.get }

const replace = method(stringPrototype, 'replace')
const regexpReplace = method(regexpPrototype, Symbol.replace)
const regexpExec = method(regexpPrototype, 'exec')
const regexpGlobal = getter(regexpPrototype, 'global')
const regexpUnicode = getter(regexpPrototype, 'unicode')
const regexpUnicodeSets = getter(regexpPrototype, 'unicodeSets')
const iterator = method(arrayPrototype, symbolIterator)
const join = method(arrayPrototype, 'join')
const every = method(arrayPrototype, 'every')
const charCodeAt = method(stringPrototype, 'charCodeAt')

function canDeferEscapes(): boolean {
  return method(stringPrototype, 'replace') === replace
    && method(regexpPrototype, Symbol.replace) === regexpReplace
    && method(regexpPrototype, 'exec') === regexpExec
    && getter(regexpPrototype, 'global') === regexpGlobal
    && getter(regexpPrototype, 'unicode') === regexpUnicode
    && getter(regexpPrototype, 'unicodeSets') === regexpUnicodeSets
}

function literal(value: string): Part { return { value, deferred: false } }

function capture(value: string, defer: boolean): Part {
  if (defer && typeof value === 'string' && canDeferEscapes()) return { value, deferred: true }
  return literal(value.replace(/\\/g, '\\\\').replace(/\|/g, '\\|'))
}

function templatePart(part: Part): Part {
  return part.deferred ? part : literal(`${part.value}`)
}

function readPost(post: EmbeddingPostProcessing | undefined, defer: boolean) {
  if (post === undefined) return { first: literal('none'), revision: literal(''), present: false }
  const first = templatePart(capture(post.kind, defer))
  const revision = templatePart(capture(post.revision, defer))
  return { first, revision, present: true }
}

function readParts(profile: EmbeddingProfile, defer: boolean): Parts {
  const identity = capture(profile.compatibilityIdentity, defer)
  const dimensions = literal(String(profile.dimensions))
  const representation = capture(profile.representation, defer)
  const normalization = capture(profile.normalization, defer)
  const post = readPost(profile.postProcessing, defer)
  const revision = capture(profile.profileRevision, defer)
  return { fields: [identity, dimensions, representation, normalization, post.first, post.revision, revision],
    postRevision: post.present }
}

function materialize(part: Part): string {
  if (!part.deferred) return part.value
  let escaped = ''
  for (let index = 0; index < part.value.length; index++) {
    const unit = part.value[index]!
    if (unit === '\\' || unit === '|') escaped += '\\'
    escaped += unit
  }
  return escaped
}

function compatibleComponents(parts: Parts): readonly string[] {
  const fields = parts.fields
  const post = materialize(fields[4]!)
  return [materialize(fields[0]!), materialize(fields[1]!), materialize(fields[2]!),
    materialize(fields[3]!), parts.postRevision ? post + ':' + materialize(fields[5]!) : post,
    materialize(fields[6]!)]
}

/** A flag word followed by seven length-prefixed UTF-16 fields. */
function pack(parts: Parts): string | undefined {
  let flags = parts.postRevision ? 128 : 0
  let packet = ''
  try {
    for (let index = 0; index < parts.fields.length; index++) {
      const part = parts.fields[index]!
      if (typeof part.value !== 'string' || part.value.length > 0xffff_ffff) return undefined
      if (part.deferred) flags |= 1 << index
      packet += fromCharCode(part.value.length >>> 16, part.value.length & 65535) + part.value
    }
    return fromCharCode(flags) + packet
  } catch (error) {
    if (error instanceof RangeError) return undefined
    throw error
  }
}

function canEncodeUnits(): boolean {
  return method(stringPrototype, 'charCodeAt') === charCodeAt && method(String, 'fromCharCode') === fromCharCode
}

function rustSpaceId(parts: Parts, rust: ReturnType<typeof getRustRuntime>): string | undefined {
  if (rust === undefined) return undefined
  const packet = pack(parts)
  if (packet === undefined) return undefined
  if (rust.embeddingSpaceIdText !== undefined) return rust.embeddingSpaceIdText(packet) ?? undefined
  if (rust.embeddingSpaceId !== undefined && canEncodeUnits()) {
    const units = rust.embeddingSpaceId(utf16Units(packet))
    if (units != null) return utf16StringFromWords(units)
  }
  return undefined
}

export function embeddingSpaceId(profile: EmbeddingProfile): EmbeddingSpaceId {
  const rust = getRustRuntime()
  const parts = readParts(profile, rust?.embeddingSpaceIdText !== undefined || rust?.embeddingSpaceId !== undefined)
  if (method(arrayPrototype, symbolIterator) === iterator && method(arrayPrototype, 'join') === join) {
    const id = rustSpaceId(parts, rust)
    if (id !== undefined) return id as EmbeddingSpaceId
  }
  return ['emb:1', ...compatibleComponents(parts)].join('|') as EmbeddingSpaceId
}

function rustSpacesEqual(left: Parts, right: Parts, rust: ReturnType<typeof getRustRuntime>): boolean | undefined {
  if (rust === undefined) return undefined
  const a = pack(left), b = pack(right)
  if (a === undefined || b === undefined) return undefined
  if (rust.embeddingSpacesEqualText !== undefined) return rust.embeddingSpacesEqualText(a, b) ?? undefined
  if (rust.embeddingSpacesEqual !== undefined && canEncodeUnits()) {
    return rust.embeddingSpacesEqual(utf16Units(a), utf16Units(b)) ?? undefined
  }
  return undefined
}

export function embeddingSpacesEqual(a: EmbeddingProfile, b: EmbeddingProfile): boolean {
  const rust = getRustRuntime()
  const defer = rust?.embeddingSpacesEqualText !== undefined || rust?.embeddingSpacesEqual !== undefined
  const left = readParts(a, defer), right = readParts(b, defer)
  if (method(arrayPrototype, 'every') === every) {
    const equal = rustSpacesEqual(left, right, rust)
    if (equal !== undefined) return equal
  }
  const leftComponents = compatibleComponents(left), rightComponents = compatibleComponents(right)
  return leftComponents.every((component, index) => component === rightComponents[index])
}
