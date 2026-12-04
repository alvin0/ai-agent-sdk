/** Preserve UTF-16 code units, including unpaired surrogates, at the Rust boundary. */
export function utf16Units(value: string): Uint16Array {
  const units = new Uint16Array(value.length)
  for (let index = 0; index < value.length; index++) units[index] = value.charCodeAt(index)
  return units
}

const ARRAY_PROTOTYPE = Array.prototype
const OWN_DESCRIPTOR = Object.getOwnPropertyDescriptor
const ARRAY_EVERY = intrinsicArrayMethod('every')
const ARRAY_PUSH = intrinsicArrayMethod('push')

function intrinsicArrayMethod(name: 'every' | 'push'): unknown {
  try {
    const method: unknown = OWN_DESCRIPTOR(ARRAY_PROTOTYPE, name)?.value
    return typeof method === 'function' && Function.prototype.toString.call(method)
      === `function ${name}() { [native code] }` ? method : undefined
  } catch { return undefined }
}

function canScanWords(words: readonly number[]): boolean {
  return ARRAY_EVERY !== undefined && OWN_DESCRIPTOR(ARRAY_PROTOTYPE, 'every')?.value === ARRAY_EVERY
    && ARRAY_PUSH !== undefined && OWN_DESCRIPTOR(ARRAY_PROTOTYPE, 'push')?.value === ARRAY_PUSH
    && OWN_DESCRIPTOR(words, 'every') === undefined
}

export function isUtf16Word(word: number): boolean {
  return (word & 0xffff) === word
}

/** Check owned numeric arrays before packing, preserving custom array methods and holes. */
export function areUtf16Words(words: readonly number[]): boolean {
  if (canScanWords(words)) {
    let index = 0
    for (; index < words.length; index++) {
      const word = words[index]
      if (word === undefined) break
      if (!isUtf16Word(word)) return false
    }
    if (index === words.length) return true
  }
  return words.every(word => (word & 0xffff) === word)
}

/** Encode owned 16-bit words in bounded argument lists without changing their code units. */
export function utf16StringFromWords(words: readonly number[] | Uint16Array, offset = 0): string {
  const chunkSize = 4_096
  if (offset === 0 && words.length <= chunkSize) return Reflect.apply(String.fromCharCode, undefined, words)
  let packed = ''
  for (let start = offset; start < words.length; start += chunkSize) {
    const end = start + chunkSize
    const chunk = words instanceof Uint16Array ? words.subarray(start, end) : words.slice(start, end)
    packed += Reflect.apply(String.fromCharCode, undefined, chunk)
  }
  return packed
}
