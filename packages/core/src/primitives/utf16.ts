/** Preserve UTF-16 code units, including unpaired surrogates, at the Rust boundary. */
export function utf16Units(value: string): Uint16Array {
  const units = new Uint16Array(value.length)
  for (let index = 0; index < value.length; index++) units[index] = value.charCodeAt(index)
  return units
}
