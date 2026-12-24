// Straight-line Get rows. Layouts come exclusively from the compiled Rust
// field lists. Complete all observable reads before borrowing the scratch
// page so a getter can synchronously start another operation.
type Source = Record<string, unknown>
const layouts = new Map<string, readonly string[]>()
function keys(layout: string) {
  const existing = layouts.get(layout)
  if (existing) return existing
  const names = layout.split(' ')
  if (layouts.size < 32) layouts.set(layout, names)
  return names
}

let scratch = new Float64Array(32)
let bytes = new Uint8Array(scratch.buffer)
const kinds = { object: 4, number: 5, string: 8, function: 9, bigint: 10, symbol: 10 }
function kindOf(value: unknown): number {
  if (value === undefined) return 0
  if (value === null) return 1
  return typeof value === 'boolean' ? 2 + Number(value) : kinds[typeof value as keyof typeof kinds]
}

function encode(registers: unknown[], failed?: Set<number>) {
  const count = registers.length
  if (count * 9 > bytes.length) {
    scratch = new Float64Array(Math.ceil(count * 9 / 8))
    bytes = new Uint8Array(scratch.buffer)
  }
  for (let i = 0; i < count; i++) {
    const value = registers[i]
    scratch[i] = typeof value === 'number' ? value : 0
    bytes[8 * count + i] = failed?.has(i) ? 7 : kindOf(value)
  }
  // Only the immutable layout is interned. References live in this reply
  // until Rust has taken the requested handles and copied the scalar page.
  return { facts: bytes.subarray(0, count * 9), registers }
}

function fields(source: Source, layout: string) {
  return encode(keys(layout).map(key => source[key]))
}

function probes(source: Source, layout: string) {
  let failed: Set<number> | undefined
  const registers = keys(layout).map((key, index) => {
    try { return source[key] } catch (error) {
      ;(failed ??= new Set()).add(index)
      return error
    }
  })
  return encode(registers, failed)
}

export const hostBatch = Object.freeze({ fields, probes })
