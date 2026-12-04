import { Buffer } from 'node:buffer'

const descriptor = Reflect.getOwnPropertyDescriptor
const apply = Reflect.apply
const getPrototypeOf = Object.getPrototypeOf
const from = Buffer.from
const decode = Buffer.prototype.toString

function isIntrinsic(method, name) {
  if (typeof method !== 'function') return false
  const source = Function.prototype.toString.call(method)
  return source.startsWith(`function ${name}(`) && source.includes('[native code]')
}

function captureGuards() {
  const words = descriptor(globalThis, 'Uint16Array')?.value
  if (!isIntrinsic(words, 'Uint16Array')) return undefined
  const prototype = words.prototype
  const typed = getPrototypeOf(prototype)
  const constructor = getPrototypeOf(words)
  if (new Uint8Array(words.of(1).buffer)[0] !== 1) return undefined
  const checks = [
    [globalThis, 'Uint16Array', words],
    [String, 'fromCharCode', descriptor(String, 'fromCharCode')?.value, 'fromCharCode'],
    [Reflect, 'apply', apply, 'apply'],
    [typed, 'subarray', descriptor(typed, 'subarray')?.value, 'subarray'],
    [typed, 'length', descriptor(typed, 'length')?.get, 'get length'],
    [prototype, 'subarray', undefined],
    [prototype, 'length', undefined],
    [prototype, 'constructor', words],
    [words, Symbol.species, undefined],
    [words, Symbol.hasInstance, undefined],
    [constructor, Symbol.hasInstance, undefined],
    [constructor, Symbol.species, descriptor(constructor, Symbol.species)?.get, 'get [Symbol.species]'],
    [ArrayBuffer.prototype, 'byteLength', descriptor(ArrayBuffer.prototype, 'byteLength')?.get, 'get byteLength'],
    [Buffer, 'from', from],
    [Buffer.prototype, 'toString', decode],
  ]
  return { words, prototype, typed, constructor, checks }
}

function initialGuards() {
  try {
    const guards = captureGuards()
    return guards?.checks.every(guard => guard[3] === undefined || isIntrinsic(guard[2], guard[3])) ? guards : undefined
  } catch {
    return undefined
  }
}

const guards = initialGuards()

function matchesGuard(guard) {
  const property = descriptor(guard[0], guard[1])
  const expected = guard[2]
  if (expected === undefined) return property === undefined
  return (guard[3]?.startsWith('get ') ? property?.get : property?.value) === expected
}

export function encodeContextUtf16(bytes) {
  if (guards === undefined) return undefined
  if (getPrototypeOf(guards.prototype) !== guards.typed || getPrototypeOf(guards.words) !== guards.constructor) {
    return undefined
  }
  for (let index = 0; index < guards.checks.length; index++) {
    if (!matchesGuard(guards.checks[index])) return undefined
  }
  return apply(decode, from(bytes), ['utf16le'])
}
