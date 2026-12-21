/** Preserve UTF-16 code units, including unpaired surrogates, at the Rust boundary. */
export function utf16Units(value: string): Uint16Array {
  const units = new Uint16Array(value.length)
  for (let index = 0; index < value.length; index++) units[index] = value.charCodeAt(index)
  return units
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
